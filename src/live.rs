use super::*;
use std::{
    io::{BufRead, BufReader},
    time::{Duration, Instant},
};
const VERSION: &str = "2025-11-25";
pub fn media(t: &str) -> String {
    match t
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_lowercase()
        .as_str()
    {
        "application/json" => "json",
        "text/event-stream" => "sse",
        "text/html" => "html",
        _ => "other",
    }
    .into()
}
struct Client {
    auto: bool,
    id: u64,
    pages: usize,
    excluded: usize,
    headers: BTreeMap<String, protocol::Mirrors>,
    url: String,
    agent: ureq::Agent,
    token: Option<String>,
    session: Option<String>,
    version: String,
}
impl Client {
    fn new(url: String, key: Option<String>) -> R<Self> {
        let u = url::Url::parse(&url).map_err(|_| "Invalid endpoint")?;
        if !u.username().is_empty()
            || u.password().is_some()
            || u.fragment().is_some()
            || u.host().is_none()
        {
            return Err("Use a URL without embedded credentials or fragments");
        }
        let local = match u.host() {
            Some(url::Host::Ipv4(a)) => a.is_loopback(),
            Some(url::Host::Ipv6(a)) => a.is_loopback(),
            Some(url::Host::Domain("localhost")) => true,
            _ => false,
        };
        if !(u.scheme() == "https" || u.scheme() == "http" && local) {
            return Err("HTTPS required except on loopback");
        }
        let token = key
            .map(|k| env::var(k).map_err(|_| "Token environment variable missing"))
            .transpose()?;
        if token.as_ref().is_some_and(|s| !valid(s)) {
            return Err("Invalid bearer token");
        }
        Ok(Self {
            auto: false,
            id: 0,
            pages: 0,
            excluded: 0,
            headers: BTreeMap::new(),
            url: u.to_string(),
            agent: ureq::AgentBuilder::new()
                .redirects(0)
                .timeout(Duration::from_secs(12))
                .build(),
            token,
            session: None,
            version: VERSION.into(),
        })
    }
    fn mode(mut self, mode: &str) -> R<Self> {
        match mode {
            "auto" | "modern" => self.version = protocol::MODERN.into(),
            "legacy" => (),
            _ => return Err("Use --protocol auto, modern or legacy"),
        }
        self.auto = mode == "auto";
        Ok(self)
    }
    fn modern(&self) -> bool {
        self.version == protocol::MODERN
    }
    fn send(&mut self, i: usize, params: &V) -> R<Step> {
        if i == 1 {
            return self.list();
        }
        let mut step = self.request(i, params)?;
        if i == 0 && self.modern() && self.auto && step.fallback {
            self.version = step.legacy.unwrap_or(VERSION).into();
            step = self.request(0, params)?;
        }
        Ok(step)
    }
    fn list(&mut self) -> R<Step> {
        let mut cursors = std::collections::BTreeSet::new();
        let mut names = std::collections::BTreeSet::new();
        let mut tools = vec![];
        let mut params = json!({});
        let mut elapsed = 0.;
        let mut size = 0;
        for page in 1..=100 {
            let mut s = self.request(1, &params)?;
            elapsed += s.ms;
            if page == 1 && s.result.is_none() {
                return Ok(s);
            }
            let mut result = s
                .result
                .take()
                .ok_or("Pagination interrupted. No partial catalog accepted")?;
            size += serde_json::to_vec(&result)
                .map_err(|_| "Invalid catalog")?
                .len();
            if size > 16_777_216 {
                return Err("Catalog exceeds 16 MiB");
            }
            let items = result
                .get_mut("tools")
                .and_then(V::as_array_mut)
                .ok_or("Invalid tools/list page")?;
            for t in items.drain(..) {
                let name = t["name"]
                    .as_str()
                    .filter(|s| baseline::valid_name(s))
                    .ok_or("Invalid tool name")?;
                if !names.insert(name.to_owned()) {
                    return Err("Duplicate tool across catalog pages");
                }
                if self.modern() {
                    let Ok(headers) = protocol::mirrors(&t["inputSchema"]) else {
                        self.excluded += 1;
                        continue;
                    };
                    if !headers.is_empty() {
                        self.headers.insert(name.to_owned(), headers);
                    }
                }
                tools.push(t);
            }
            match &result["nextCursor"] {
                V::Null => {
                    self.pages = page;
                    s.params = json!({});
                    s.ms = (elapsed * 100.).round() / 100.;
                    s.result = Some(json!({"tools":tools}));
                    return Ok(s);
                }
                V::String(c) if cursors.insert(c.clone()) => params = json!({"cursor":c}),
                V::String(_) => return Err("Repeated pagination cursor"),
                _ => return Err("Invalid pagination cursor"),
            }
        }
        Err("Catalog exceeded 100 pages")
    }
    fn request(&mut self, i: usize, params: &V) -> R<Step> {
        let init = i == 0;
        let mut req = self
            .agent
            .post(&self.url)
            .set("Content-Type", "application/json")
            .set("Accept", "application/json, text/event-stream");
        let modern = self.modern();
        let method = if i == 3 {
            "notifications/initialized"
        } else if modern && init {
            "server/discover"
        } else {
            METHODS[i]
        };
        if modern {
            req = req.set("Mcp-Method", method);
            if i == 2 {
                req = protocol::headers(
                    req,
                    params,
                    self.headers
                        .get(params["name"].as_str().unwrap_or(""))
                        .unwrap_or(&BTreeMap::new()),
                )?;
            }
        }
        if !init || modern {
            req = req.set("MCP-Protocol-Version", &self.version)
        }
        if let Some(s) = &self.session {
            req = req.set("Mcp-Session-Id", s)
        }
        if let Some(t) = &self.token {
            req = req.set("Authorization", &format!("Bearer {t}"))
        }
        self.id += 1;
        let wire = if init && !modern {
            let mut v = params.clone();
            v["protocolVersion"] = json!(self.version);
            v
        } else if modern {
            protocol::params(if init { &V::Null } else { params })
        } else {
            params.clone()
        };
        let payload = if i == 3 {
            json!({"jsonrpc":"2.0","method":"notifications/initialized"})
        } else {
            json!({"jsonrpc":"2.0","method":method,"id":self.id,"params":wire})
        };
        let start = Instant::now();
        let now = || (start.elapsed().as_micros() as f64 / 10.).round() / 100.;
        let resp = match req.send_string(&payload.to_string()) {
            Ok(r) | Err(ureq::Error::Status(_, r)) => r,
            Err(ureq::Error::Transport(e)) => {
                return Err(match e.kind() {
                    ureq::ErrorKind::Dns => "Endpoint DNS lookup failed",
                    ureq::ErrorKind::ConnectionFailed => "Endpoint connection failed",
                    ureq::ErrorKind::BadHeader => "Invalid HTTP header",
                    _ => "HTTP connection, TLS or timeout failure",
                })
            }
        };
        let mut s = Step {
            params: params.clone(),
            status: resp.status(),
            auth: Some(oauth::Challenge::parse(&resp.all("WWW-Authenticate"))),
            mime: media(resp.header("Content-Type").unwrap_or("")),
            ..Default::default()
        };
        if init && !modern {
            if let Some(v) = resp.header("Mcp-Session-Id") {
                if !valid(v) {
                    return Err("Invalid MCP session header");
                }
                self.session = Some(v.into())
            }
        }
        if init && modern && s.status == 400 {
            let error =
                serde_json::from_reader::<_, V>(resp.into_reader().take(65536)).unwrap_or(V::Null);
            s.legacy = Some(legacy_response(&error)?);
            s.fallback = true;
            return Ok(s);
        }
        if s.status != 200 || i == 3 {
            s.ms = now();
            return Ok(s);
        }
        let mut reader = BufReader::new(resp.into_reader().take(8_388_609));
        let packet: V = match s.mime.as_str() {
            "json" => {
                serde_json::from_reader(reader).map_err(|_| "Invalid or oversized JSON response")?
            }
            "sse" => {
                let mut data = String::new();
                loop {
                    let mut line = String::new();
                    if reader
                        .read_line(&mut line)
                        .map_err(|_| "Stream read failed")?
                        == 0
                    {
                        return Err("Stream ended without a complete response");
                    }
                    let line = line.trim_end_matches(['\r', '\n']);
                    if let Some(v) = line.strip_prefix("data:") {
                        data.push_str(v);
                        data.push('\n')
                    }
                    if !line.is_empty() || data.trim().is_empty() {
                        continue;
                    }
                    let f: V = serde_json::from_str(&data).map_err(|_| "Malformed SSE data")?;
                    data.clear();
                    if f["method"] == "notifications/progress"
                        && f["params"]["progressToken"] == "edge-sample"
                    {
                        if !f["params"]["progress"].is_number() {
                            return Err("Expected numeric progress");
                        }
                        s.progress.push((f["params"]["progress"].clone(), now()));
                    }
                    if f.get("result").is_some() || f.get("error").is_some() {
                        break f;
                    }
                }
            }
            _ => return Ok(s),
        };
        s.ms = now();
        if init
            && modern
            && packet.get("error").is_some()
            && packet.get("result").is_none()
            && packet["error"]["code"] == -32601
            && packet["id"] == self.id
            && packet["jsonrpc"] == "2.0"
        {
            s.fallback = true;
            return Ok(s);
        }
        if init
            && modern
            && packet["error"]["code"] == -32022
            && packet["id"] == self.id
            && packet["jsonrpc"] == "2.0"
            && packet.get("result").is_none()
        {
            s.legacy = Some(legacy_response(&packet)?);
            s.fallback = true;
            return Ok(s);
        }
        if packet["id"] != json!(self.id) || packet["jsonrpc"] != "2.0" {
            return Err("Invalid JSON-RPC envelope or response ID");
        }
        if packet.get("error").is_some() && packet.get("result").is_some() {
            return Err("Ambiguous JSON-RPC response");
        }
        s.result = packet.get("result").cloned();
        if init && modern {
            if let Some(v) = &s.result {
                if !v["supportedVersions"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|x| x == protocol::MODERN))
                    || !v["capabilities"].is_object()
                {
                    return Err("Invalid or incompatible server/discover result");
                }
                s.result = Some(
                    json!({"capabilities":v["capabilities"],"serverInfo":v["_meta"]["io.modelcontextprotocol/serverInfo"],"instructions":v["instructions"]}),
                );
            }
            return Ok(s);
        }
        if init {
            if let Some(ref r) = s.result {
                self.version = match r["protocolVersion"].as_str() {
                    Some(v @ ("2025-11-25" | "2025-06-18" | "2025-03-26")) => v.into(),
                    _ => return Err("Unsupported protocol. This preview needs a 2025 handshake"),
                }
            }
        }
        Ok(s)
    }
}
fn valid(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_graphic())
}
fn initialize() -> V {
    json!({"protocolVersion":VERSION,"clientInfo":{"name":"mcpedge","version":env!("CARGO_PKG_VERSION")},"capabilities":{}})
}

fn legacy_response(v: &V) -> R<&'static str> {
    match v["error"]["code"].as_i64() {
        Some(-32022) => [VERSION, "2025-06-18", "2025-03-26"]
            .into_iter()
            .find(|k| {
                v["error"]["data"]["supported"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|x| x == *k))
            })
            .ok_or("Unsupported modern protocol version"),
        Some(-32020) => Err("MCP header mismatch"),
        _ => Ok(VERSION),
    }
}
pub fn discover(flags: BTreeMap<String, String>) -> R<V> {
    Ok(inventory(flags)?.0)
}
pub fn inventory(mut flags: BTreeMap<String, String>) -> R<(V, V)> {
    let mut client = Client::new(
        flags.remove("--direct").ok_or("Missing --direct")?,
        flags.remove("--direct-token-env"),
    )?
    .mode(flags.remove("--protocol").as_deref().unwrap_or("auto"))?;
    if !flags.is_empty() {
        return Err("Discovery accepts only --direct and --direct-token-env");
    }
    discover_catalog(&mut client, false)
}
pub fn access(url: String, key: Option<String>, mode: &str) -> R<(V, V)> {
    if url::Url::parse(&url)
        .map_err(|_| "Invalid endpoint")?
        .query()
        .is_some()
    {
        return Err("Access contracts require endpoints without query strings");
    }
    let mut client = Client::new(url, key)?.mode(mode)?;
    discover_catalog(&mut client, true)
}
fn discover_catalog(client: &mut Client, access: bool) -> R<(V, V)> {
    let denied = |status: u16, stage: &str| Ok((V::Null, json!({"http":status,"stage":stage})));
    let init = client.send(0, &initialize())?;
    if access && matches!(init.status, 401 | 403) {
        return denied(
            init.status,
            if client.modern() {
                "server/discover"
            } else {
                "initialize"
            },
        );
    }
    if init.status == 401 {
        return Err("HTTP 401 before discovery. Check credentials or run oauth");
    }
    if init.status == 403 {
        return Err("HTTP 403 before discovery. Check access policy");
    }
    if init.status != 200 || !init.result.is_some_and(|r| r.is_object()) {
        return Err("Initialization failed. Check endpoint and credentials");
    }
    if !client.modern() && client.send(3, &V::Null)?.status != 202 {
        return Err("Initialization notification was not accepted");
    }
    let page = client.send(1, &json!({}))?;
    if access && matches!(page.status, 401 | 403) {
        return denied(page.status, "tools/list");
    }
    let list = page.result.ok_or("No tools/list result")?;
    Ok((
        list,
        json!({"protocol":client.version,"pages":client.pages,"excluded":client.excluded}),
    ))
}
pub fn run(flags: BTreeMap<String, String>, o: Opt) -> R<V> {
    measure(flags, o, false)
}
pub fn measure(mut flags: BTreeMap<String, String>, mut o: Opt, collect: bool) -> R<V> {
    let n = flags
        .remove("--runs")
        .map(|v| {
            v.parse::<usize>()
                .ok()
                .filter(|n| (5..=100).contains(n))
                .ok_or("--runs must be 5 to 100")
        })
        .transpose()?
        .unwrap_or(1);
    let policy = if n > 1 {
        let policy = latency::Policy::parse(&mut flags, o.slow)?;
        // Evaluate completion times across the whole sample. Keep semantic and progress checks active.
        o.slow = f64::INFINITY;
        Some(policy)
    } else {
        None
    };
    let direct = flags.remove("--direct").ok_or("Missing --direct")?;
    let remote = flags.remove("--remote").ok_or("Missing --remote")?;
    let dt = flags.remove("--direct-token-env");
    let rt = flags.remove("--remote-token-env");
    let mode = flags.remove("--protocol").unwrap_or_else(|| "auto".into());
    let tool = flags.remove("--call");
    let path = flags.remove("--args-file");
    if !flags.is_empty() || tool.is_none() && (path.is_some() || o.require) {
        return Err("Unknown flag or missing --call");
    }
    let args = if let Some(f) = path {
        serde_json::from_str::<V>(&file(&f)?).map_err(|_| "Invalid JSON arguments")?
    } else {
        json!({})
    };
    if !args.is_object() {
        return Err("Tool arguments must be an object");
    }
    let params = [
        initialize(),
        json!({}),
        json!({"name":tool,"arguments":args,"_meta":{"progressToken":"edge-sample"}}),
    ];
    let Some(policy) = policy else {
        return once(
            Client::new(direct, dt)?.mode(&mode)?,
            Client::new(remote, rt)?.mode(&mode)?,
            &params,
            &o,
            &mut latency::Pair::default(),
            false,
            None,
        );
    };

    let mut pairs = Vec::with_capacity(n);
    let mut updates = Vec::new();
    for i in 0..n {
        let mut pair = latency::Pair::default();
        let result = once(
            Client::new(direct.clone(), dt.clone())?.mode(&mode)?,
            Client::new(remote.clone(), rt.clone())?.mode(&mode)?,
            &params,
            &o,
            &mut pair,
            i % 2 == 1,
            Some(&policy),
        );
        let mut v =
            result.unwrap_or_else(|reason| json!({"verdict":"inconclusive","reason":reason}));
        if v["verdict"] != "unchanged" {
            v["runs_requested"] = json!(n);
            v["stopped_at_run"] = json!(i + 1);
            return Ok(v);
        }
        if collect {
            updates.push(json!([
                v["timing"]["direct"]["updates_ms"],
                v["timing"]["route"]["updates_ms"]
            ]));
        }
        if pairs
            .first()
            .is_some_and(|p: &latency::Pair| p.modern != pair.modern)
        {
            return Err("Protocol changed between pairs");
        }
        pairs.push(pair);
    }
    let mut report = policy.report(&pairs)?;
    if collect && tool.is_some() {
        for (row, u) in report["samples"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .zip(updates)
        {
            row["updates_ms"] = u;
        }
    }
    Ok(report)
}

fn once(
    mut a: Client,
    mut b: Client,
    params: &[V; 3],
    o: &Opt,
    pair: &mut latency::Pair,
    reverse: bool,
    policy: Option<&latency::Policy>,
) -> R<V> {
    let send = |a: &mut Client, b: &mut Client, i, p: &V| -> R<(Step, Step)> {
        let direct = |client: &mut Client| {
            client.send(i, p).map_err(|_| {
                "Direct request failed. Check reachability, TLS, protocol and response framing"
            })
        };
        let route = |client: &mut Client| {
            client.send(i, p).map_err(|_| {
                "Route request failed. Check reachability, TLS, protocol and response framing"
            })
        };
        if reverse {
            let y = route(b)?;
            Ok((direct(a)?, y))
        } else {
            Ok((direct(a)?, route(b)?))
        }
    };
    for (i, p) in params.iter().enumerate() {
        let (x, y) = send(&mut a, &mut b, i, p)?;
        let mixed = a.modern() != b.modern();
        pair.modern = a.modern() && b.modern();
        pair.record(&x, &y);
        if i == 0 && mixed && x.result.is_some() && y.result.is_some() {
            if policy.is_some() {
                return Err("Mixed protocol timing is not comparable");
            }
            let legacy = if a.modern() { &mut b } else { &mut a };
            if legacy.send(3, &V::Null)?.status != 202 {
                return Err("Legacy initialized notification failed");
            }
            continue;
        }
        let annotate = |mut v: V| {
            v[if i == 0 && (x.result.is_none() || y.result.is_none()) {
                "attempted_protocols"
            } else {
                "protocols"
            }] = json!([a.version, b.version]);
            if i >= 1 {
                v["catalog_pages"] = json!([a.pages, b.pages]);
                v["excluded_tools"] = json!([a.excluded, b.excluded]);
            }
            if mixed {
                v["negotiation_comparable"] = json!(false);
            }
            v
        };
        if let Some(mut v) = diff(i, &x, &y, o)? {
            if i == 0 && pair.modern {
                v["stage"] = json!("server/discover")
            }
            return Ok(annotate(v));
        }
        if i == 0 {
            if let Some(p) = policy {
                p.validate(
                    3 + usize::from(params[2]["name"].is_string()) - usize::from(pair.modern),
                    pair.modern,
                )?
            }
        }
        if i == 0 && pair.modern {
            continue;
        }
        if i == 0 {
            let (l, r) = send(&mut a, &mut b, 3, &V::Null)?;
            pair.record(&l, &r);
            if let Some(v) = oauth::challenge_diff("notifications/initialized", &l, &r) {
                return Ok(v);
            }
            if l.status != r.status {
                return Ok(
                    json!({"verdict":"changed","stage":"notifications/initialized","findings":["HTTP status changed"],"evidence":{"http":[l.status,r.status]}}),
                );
            }
            if l.status != 202 {
                return Err("Initialization notification was not accepted");
            }
            continue;
        }
        if i == 1 {
            if let Some(name) = params[2]["name"].as_str() {
                if !catalog(x.result.as_ref().unwrap())?.contains_key(name) {
                    return Err("Selected tool is not advertised");
                }
            } else {
                return Ok(annotate(same(&x, &y, false)));
            }
        }
        if i == 2 {
            return Ok(annotate(same(&x, &y, true)));
        }
    }
    unreachable!()
}

pub fn oauth_probe(mut flags: BTreeMap<String, String>) -> R<V> {
    let mut a = Client::new(flags.remove("--direct").ok_or("Missing --direct")?, None)?;
    let mut b = Client::new(flags.remove("--remote").ok_or("Missing --remote")?, None)?;
    if !flags.is_empty() || [&a.url, &b.url].iter().any(|s| s.contains('?')) {
        return Err("OAuth accepts only --direct and --remote without query parameters");
    }
    let (x, y) = (a.send(0, &initialize())?, b.send(0, &initialize())?);
    oauth::inspect(&x, &y, &a.url, &b.url)
}

// Single unauthenticated observation, without metadata fetches or retries.
pub fn challenge(url: String) -> R<V> {
    if url.contains('?') {
        return Err("Challenge endpoints must be query-free");
    }
    let step = Client::new(url, None)?.send(0, &initialize())?;
    if step.status != 401 {
        return Err("Expected HTTP 401 challenge");
    }
    let mut v = step.auth.ok_or("No header evidence")?.summary();
    v["http"] = json!(401);
    Ok(v)
}
