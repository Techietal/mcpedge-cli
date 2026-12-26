// Keep untrusted header values internal. Reports contain only selected facts.
use super::*;
use url::Url;

#[derive(Default)]
pub struct Challenge {
    present: bool,
    bearer: bool,
    metadata: Option<String>,
    malformed: bool,
}

impl Challenge {
    pub fn parse(values: &[&str]) -> Self {
        let mut out = Self {
            present: !values.is_empty(),
            ..Default::default()
        };
        for value in values {
            let mut bearer = false;
            let (mut start, mut quote, mut escape) = (0, false, false);
            for (end, ch) in value
                .char_indices()
                .chain(std::iter::once((value.len(), ',')))
            {
                if escape {
                    escape = false;
                    continue;
                }
                match ch {
                    '\\' if quote => escape = true,
                    '"' => quote = !quote,
                    ',' if !quote => {
                        let part = value[start..end].trim();
                        start = end + 1;
                        if part.is_empty() {
                            continue;
                        }
                        let i = part.find([' ', '\t', '=']).unwrap_or(part.len());
                        let (word, tail) = part.split_at(i);
                        let param = if tail.trim_start().starts_with('=') {
                            part
                        } else {
                            bearer = word.eq_ignore_ascii_case("bearer");
                            out.bearer |= bearer;
                            tail.trim_start()
                        };
                        if !bearer {
                            continue;
                        }
                        if let Some((name, v)) = param.split_once('=') {
                            if name.trim().eq_ignore_ascii_case("resource_metadata") {
                                let v = v.trim();
                                let v = v
                                    .strip_prefix('"')
                                    .and_then(|x| x.strip_suffix('"'))
                                    .unwrap_or(v);
                                if v.is_empty() || out.metadata.replace(v.to_owned()).is_some() {
                                    out.malformed = true
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            out.malformed |= quote;
        }
        out
    }
    pub fn summary(&self) -> V {
        json!({"www_authenticate":self.present,"bearer":self.bearer,"resource_metadata":self.metadata.is_some(),"ambiguous":self.malformed})
    }
}

fn changed(stage: &str, issue: &str, left: V, right: V, next: &str) -> V {
    json!({"verdict":"changed","stage":stage,"findings":[issue],"evidence":{"direct":left,"route":right},"next":next})
}

pub fn challenge_diff(stage: &str, a: &Step, b: &Step) -> Option<V> {
    if a.status != 401 || b.status != 401 {
        return None;
    }
    let (l, r) = (a.auth.as_ref()?, b.auth.as_ref()?);
    let issue = if l.present != r.present {
        if l.present {
            "WWW-Authenticate missing on route"
        } else {
            "WWW-Authenticate missing on direct endpoint"
        }
    } else if l.malformed || r.malformed {
        return None;
    } else if l.bearer != r.bearer {
        "Bearer challenge changed"
    } else if l.metadata.is_some() != r.metadata.is_some() {
        "Bearer resource_metadata parameter changed"
    } else {
        return None;
    };
    let mut report=changed(stage,issue,l.summary(),r.summary(),"Compare 401 response headers at each hop. Check WWW-Authenticate forwarding and well-known metadata discovery.");
    report["evidence"]["http"] = json!([401, 401]);
    Some(report)
}

const RESOURCE: &str = "/.well-known/oauth-protected-resource";
const SERVER: &str = "/.well-known/oauth-authorization-server";

fn document(agent: &ureq::Agent, url: &Url) -> R<(V, V)> {
    let response = match agent
        .get(url.as_str())
        .set("Accept", "application/json")
        .call()
    {
        Ok(r) | Err(ureq::Error::Status(_, r)) => r,
        Err(_) => return Err("OAuth metadata request failed"),
    };
    let status = response.status();
    let mime = live::media(response.header("Content-Type").unwrap_or(""));
    let mut body = V::Null;
    if status == 200 && mime == "json" {
        let mut bytes = Vec::new();
        response
            .into_reader()
            .take(1048577)
            .read_to_end(&mut bytes)
            .map_err(|_| "Metadata read failed")?;
        if bytes.len() <= 1048576 {
            body = serde_json::from_slice(&bytes).unwrap_or(V::Null)
        }
    }
    Ok((
        json!({"http":status,"media":mime,"object":body.is_object()}),
        body,
    ))
}

// Only request known paths at the operator's exact origin, never an arbitrary
// URL supplied by a remote challenge. No cookies, tokens or redirects.
fn resource(agent: &ureq::Agent, base: &Url, c: &Challenge) -> R<(V, V)> {
    let path = format!("{}{}", RESOURCE, base.path().trim_end_matches('/'));
    let root = base.join(RESOURCE).map_err(|_| "Invalid metadata origin")?;
    let scoped = base.join(&path).map_err(|_| "Invalid resource path")?;
    let target = match &c.metadata {
        Some(href) => {
            let target = Url::parse(href).map_err(|_| "Invalid resource_metadata URI")?;
            if target != root && target != scoped {
                return Err("Only same-origin standard resource metadata URLs are supported");
            }
            target
        }
        None => scoped.clone(),
    };
    let (mut facts, mut body) = document(agent, &target)?;
    if c.metadata.is_none() && facts["http"] == 404 && target != root {
        (facts, body) = document(agent, &root)?;
        facts["root_path"] = json!(true);
    } else {
        facts["root_path"] = json!(target == root)
    }
    if body.is_object() {
        facts["resource_matches"] = json!(body["resource"] == base.as_str());
        facts["single_server"] = json!(body["authorization_servers"]
            .as_array()
            .is_some_and(|s| s.len() == 1 && s[0].is_string()));
    }
    Ok((facts, body))
}

fn server(agent: &ureq::Agent, base: &Url, doc: &V) -> R<V> {
    let id = doc["authorization_servers"][0]
        .as_str()
        .ok_or("Missing authorization server")?;
    let origin = base.origin().ascii_serialization();
    if id != origin && id != format!("{origin}/") {
        return Err("Only a same-origin root authorization server is supported");
    }
    let (mut facts, data) = document(
        agent,
        &base.join(SERVER).map_err(|_| "Invalid server origin")?,
    )?;
    if data.is_object() {
        facts["issuer_matches"] = json!(data["issuer"] == id);
        facts["s256"] = json!(data["code_challenge_methods_supported"]
            .as_array()
            .is_some_and(|a| a.iter().any(|x| x == "S256")));
    }
    Ok(facts)
}

pub fn inspect(a: &Step, b: &Step, left: &str, right: &str) -> R<V> {
    if a.status != b.status {
        return Ok(changed(
            "initialize",
            "OAuth HTTP status changed",
            json!(a.status),
            json!(b.status),
            "Check authentication policy and redirects.",
        ));
    }
    if a.status != 401 {
        return Err("OAuth discovery requires two unauthenticated HTTP 401 responses");
    }
    if let Some(v) = challenge_diff("initialize", a, b) {
        return Ok(v);
    }
    let (l, r) = (
        a.auth.as_ref().ok_or("Unknown challenge")?,
        b.auth.as_ref().ok_or("Unknown challenge")?,
    );
    if l.malformed || r.malformed {
        return Err("Ambiguous OAuth challenge");
    }
    if l.present && !l.bearer {
        return Err("No Bearer challenge on either path");
    }
    let parse = |s: &str| Url::parse(s).map_err(|_| "Invalid endpoint");
    let (x, y) = (parse(left)?, parse(right)?);
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout(std::time::Duration::from_secs(12))
        .build();
    let (lf, ld) = resource(&agent, &x, l)?;
    let (rf, rd) = resource(&agent, &y, r)?;
    if lf != rf {
        return Ok(changed(
            "oauth/resource",
            "Protected resource metadata changed",
            lf,
            rf,
            "Check resource identifiers and well-known endpoint routing.",
        ));
    }
    if lf["resource_matches"] != true || lf["single_server"] != true {
        return Err("Both paths lack usable single-server protected resource metadata");
    }
    let ls = server(&agent, &x, &ld)?;
    let rs = server(&agent, &y, &rd)?;
    if ls != rs {
        return Ok(changed(
            "oauth/issuer",
            "Authorization server metadata changed",
            ls,
            rs,
            "Check issuer identity, metadata delivery and advertised PKCE S256 support.",
        ));
    }
    if ls["issuer_matches"] != true || ls["s256"] != true {
        return Err("Both paths lack matching issuer or advertised S256 support");
    }
    Ok(
        json!({"verdict":"unchanged","scope":"OAuth discovery only","evidence":{"challenge":l.summary(),"resource":lf,"issuer":ls}}),
    )
}

// Exporters must record [] explicitly for an observed absence. A missing
// field might just mean that the recorder filtered authentication headers.
pub fn captured(headers: &V) -> Option<Challenge> {
    let mut fields = headers.as_object()?.iter().filter(|(key, _)| {
        key.eq_ignore_ascii_case("www-authenticate") || key.eq_ignore_ascii_case("www_authenticate")
    });
    let (_, value) = fields.next()?;
    if fields.next().is_some() {
        return None;
    }
    match value {
        V::String(v) => Some(Challenge::parse(&[v])),
        V::Array(items) => Some(Challenge::parse(
            &items.iter().map(V::as_str).collect::<Option<Vec<_>>>()?,
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bearer_parameters() {
        let c = Challenge::parse(&[
            r#"Basic realm="x, Bearer resource_metadata=bogus", bEaReR realm="r", RESOURCE_METADATA = "https://example.org/a,b""#,
        ]);
        assert!(c.bearer && !c.malformed);
        assert_eq!(c.metadata.as_deref(), Some("https://example.org/a,b"));
    }
    #[test]
    fn challenge_boundaries() {
        let c = Challenge::parse(&["Bearer realm=api", "Basic resource_metadata=wrong"]);
        assert!(c.bearer && c.metadata.is_none());
        assert!(Challenge::parse(&["Bearer resource_metadata=a, resource_metadata=b"]).malformed);
        assert!(Challenge::parse(&["Bearer realm=\"bad"]).malformed);
    }
    #[test]
    fn offline_omission_is_unknown() {
        assert!(captured(&json!({})).is_none());
        assert!(!captured(&json!({"WWW-Authenticate":[]})).unwrap().present);
        assert!(
            captured(&json!({"www_authenticate":["Basic","Bearer"]}))
                .unwrap()
                .bearer
        );
    }
    #[test]
    fn untrusted_discovery_targets_are_rejected() {
        let base = Url::parse("https://example.org/mcp").unwrap();
        for raw in [
            "https://other.invalid/.well-known/oauth-protected-resource",
            "https://example.org/custom",
            "https://example.org/.well-known/oauth-protected-resource?secret=test",
            "http://127.0.0.1/",
        ] {
            let c = Challenge::parse(&[&format!("Bearer resource_metadata=\"{raw}\"")]);
            assert_eq!(
                resource(&ureq::Agent::new(), &base, &c).unwrap_err(),
                "Only same-origin standard resource metadata URLs are supported"
            )
        }
    }
}
