// Compare declared credential profiles. No JWT decoding or permission inference from names.
use super::*;
use diagnose::{label, relative};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet as Set, path::Path};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    name: String,
    expect: String,
    #[serde(default)]
    anonymous: bool,
    #[serde(default)]
    minimum_tools: u64,
    #[serde(default)]
    required: Vec<String>,
    #[serde(default)]
    forbidden: Vec<String>,
    #[serde(default)]
    scopes: BTreeMap<String, String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Point {
    name: String,
    url_env: Option<String>,
    #[serde(default)]
    tokens: BTreeMap<String, String>,
    #[serde(default)]
    captures: BTreeMap<String, String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Contract {
    version: u8,
    check: String,
    protocol: String,
    profile: Vec<Profile>,
    checkpoint: Vec<Point>,
}
const BAD: &str = "Invalid access contract or incomplete profile bindings";
fn unique<'a>(items: impl Iterator<Item = &'a String>) -> bool {
    let mut seen = Set::new();
    items.into_iter().all(|s| label(s) && seen.insert(s))
}
fn validate(c: &Contract, live: bool) -> R<()> {
    if c.version != 1
        || c.check != "access"
        || !matches!(
            c.protocol.as_str(),
            "modern" | "legacy" | "auto" | "manifest"
        )
        || live && c.protocol == "manifest"
        || !(1..=8).contains(&c.profile.len())
        || !(1..=8).contains(&c.checkpoint.len())
        || !unique(c.profile.iter().map(|p| &p.name))
        || !unique(c.checkpoint.iter().map(|p| &p.name))
        || c.profile.iter().filter(|p| p.anonymous).count() > 1
    {
        return Err(BAD);
    }
    for p in &c.profile {
        let mut names = Set::new();
        if !p
            .required
            .iter()
            .chain(&p.forbidden)
            .all(|s| baseline::valid_name(s) && names.insert(s))
            || !matches!(p.expect.as_str(), "catalog" | "401" | "403" | "manifest")
            || (p.expect == "manifest") != (c.protocol == "manifest")
            || !p.scopes.is_empty() && p.expect != "manifest"
            || p.scopes
                .iter()
                .any(|(k, v)| !baseline::valid_name(k) || !label(v) || p.forbidden.contains(k))
            || matches!(p.expect.as_str(), "401" | "403")
                && (!names.is_empty() || p.minimum_tools > 0)
        {
            return Err(BAD);
        }
    }
    for q in &c.checkpoint {
        if live {
            if !q.captures.is_empty()
                || !q.url_env.as_deref().is_some_and(label)
                || !unique(q.tokens.values())
                || q.tokens.len() != c.profile.iter().filter(|p| !p.anonymous).count()
                || c.profile
                    .iter()
                    .any(|p| q.tokens.contains_key(&p.name) == p.anonymous)
            {
                return Err(BAD);
            }
            let mut seen = Set::new();
            for key in q.tokens.values() {
                let val = env::var(key).map_err(|_| "Missing credential binding")?;
                if val.is_empty() || !seen.insert(val) {
                    return Err("Missing or reused profile credential at checkpoint");
                }
            }
        } else if !q.tokens.is_empty()
            || q.url_env.is_some()
            || q.captures.len() != c.profile.len()
            || c.profile.iter().any(|p| !q.captures.contains_key(&p.name))
        {
            return Err(BAD);
        }
    }
    Ok(())
}
fn observe(q: &Point, p: &Profile, root: &Path, mode: &str) -> R<V> {
    let (list, info) = if let Some(url) = &q.url_env {
        live::access(
            env::var(url).map_err(|_| "Missing endpoint binding")?,
            q.tokens.get(&p.name).cloned(),
            mode,
        )?
    } else {
        let raw = file(&relative(root, &q.captures[&p.name])?)?;
        let mut doc: V = serde_json::from_str(&raw).map_err(|_| "Invalid access capture")?;
        if mode == "manifest" {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Entry {
                name: String,
                scope: String,
            }
            let actions: Vec<Entry> =
                serde_json::from_value(doc).map_err(|_| "Expected a complete action manifest")?;
            let mut scopes = BTreeMap::new();
            for a in actions {
                if !baseline::valid_name(&a.name)
                    || !label(&a.scope)
                    || scopes.insert(a.name, a.scope).is_some()
                {
                    return Err("Invalid or duplicate action");
                }
            }
            return Ok(json!({"actions":scopes}));
        }
        if matches!(doc["http"].as_u64(), Some(401 | 403))
            && doc.as_object().is_some_and(|o| o.len() == 2)
            && matches!(
                doc["stage"].as_str(),
                Some("server/discover" | "initialize" | "tools/list")
            )
        {
            return Ok(doc);
        }
        if doc["http"] != 200
            || doc.as_object().map(|o| o.len()) != Some(3)
            || doc.get("catalog").is_none()
        {
            return Err("Expected http, protocol and catalog");
        }
        let data = doc["catalog"].take();
        if data.get("error").is_some()
            || data.get("pages").is_some() && data.as_object().map(|m| m.len()) != Some(1)
        {
            return Err("Ambiguous access capture");
        }
        let pages = data["pages"].as_array().map_or(1, Vec::len);
        (
            baseline::parse(data)?,
            json!({"protocol":doc["protocol"],"pages":pages,"excluded":0}),
        )
    };
    if info.get("http").is_some() {
        return Ok(info);
    }
    if info["excluded"] != 0 {
        return Err("Invalid tool annotations prevent complete visibility comparison");
    }
    let tools = catalog(&list)?;
    if info["protocol"] == protocol::MODERN
        && tools
            .values()
            .any(|t| protocol::mirrors(&t["inputSchema"]).is_err())
    {
        return Err("Invalid tool annotations");
    }
    Ok(
        json!({"http":200,"protocol":info["protocol"],"pages":info["pages"],"tools":tools.into_keys().collect::<Vec<_>>()}),
    )
}
fn names(e: &V) -> Set<&str> {
    if let Some(m) = e["actions"].as_object() {
        return m.keys().map(String::as_str).collect();
    }
    e["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(V::as_str)
        .collect()
}
fn evaluate(p: &Profile, e: &V, mode: &str) -> R<(Vec<String>, String)> {
    if mode == "manifest" {
        let map = e["actions"].as_object().ok_or(BAD)?;
        let mut counts = BTreeMap::new();
        for (k, v) in map {
            if !baseline::valid_name(k) {
                return Err(BAD);
            }
            *counts
                .entry(v.as_str().filter(|s| label(s)).ok_or(BAD)?)
                .or_insert(0usize) += 1
        }
        let mut rules = rules_for_names(p, &names(e));
        for (name, expected) in &p.scopes {
            if map.get(name).and_then(V::as_str) != Some(expected) {
                rules.push(format!("scope {name} expected {expected}"))
            }
        }
        return Ok((
            rules,
            format!(
                "{} declared actions · {}",
                map.len(),
                counts
                    .iter()
                    .map(|(s, n)| format!("{n} {s}"))
                    .collect::<Vec<_>>()
                    .join(" · ")
            ),
        ));
    }
    let http = e["http"].as_u64().ok_or(BAD)?;
    let mut rules = vec![];
    if http != 200 {
        let stage = e["stage"].as_str().ok_or(BAD)?;
        if !matches!(http, 401 | 403)
            || !matches!(stage, "initialize" | "server/discover" | "tools/list")
            || mode == "modern" && stage == "initialize"
            || mode == "legacy" && stage == "server/discover"
            || e.as_object().map(|o| o.len()) != Some(2)
        {
            return Err(BAD);
        }
        if p.expect != http.to_string() {
            rules.push(format!("unexpected HTTP {http}"))
        }
        return Ok((
            rules,
            format!("HTTP {http} at {stage} · expected {}", p.expect),
        ));
    }
    let version = e["protocol"].as_str().ok_or(BAD)?;
    let tools = names(e);
    let pages = e["pages"].as_u64().ok_or(BAD)?;
    if !matches!(
        version,
        protocol::MODERN | "2025-11-25" | "2025-06-18" | "2025-03-26"
    ) || mode == "modern" && version != protocol::MODERN
        || mode == "legacy" && version == protocol::MODERN
        || !(1..=100).contains(&pages)
        || e["tools"].as_array().map(Vec::len) != Some(tools.len())
        || !tools.iter().all(|t| baseline::valid_name(t))
    {
        return Err(BAD);
    }
    if p.expect != "catalog" {
        rules.push("unexpected catalog".into())
    }
    rules.extend(rules_for_names(p, &tools));
    Ok((
        rules,
        format!(
            "{} tools · {version} · {pages} page(s) · expected {} · minimum {}",
            tools.len(),
            p.expect,
            p.minimum_tools
        ),
    ))
}

fn delta(a: &V, b: &V, axis: &str) -> V {
    let (x, y) = (&a["evidence"], &b["evidence"]);
    let mut d = json!({"from":a["name"],"to":b["name"],"axis":axis,"http":[x["http"],y["http"]]});
    if axis == "route" {
        d["transition"] = json!(match (a["status"].as_str(), b["status"].as_str()) {
            (Some("pass"), Some("fail")) => "regression",
            (Some("fail"), Some("pass")) => "recovery",
            (Some("unknown"), _) | (_, Some("unknown")) => "unknown",
            _ => "stable",
        });
    }
    if x["actions"].is_object() && y["actions"].is_object()
        || x["http"] == 200 && y["http"] == 200 && x["protocol"] == y["protocol"]
    {
        let (l, r) = (names(x), names(y));
        if x["actions"].is_object() {
            d["scope_changed"] = json!(l
                .intersection(&r)
                .filter(|k| x["actions"][**k] != y["actions"][**k])
                .collect::<Vec<_>>());
        }
        d["removed"] = json!(l.difference(&r).collect::<Vec<_>>());
        d["added"] = json!(r.difference(&l).collect::<Vec<_>>());
    }
    d
}
pub fn run(path: &str, raw: &str, live: bool) -> R<V> {
    let c: Contract = toml::from_str(raw).map_err(|_| BAD)?;
    validate(&c, live)?;
    let root = Path::new(path).parent().ok_or(BAD)?;
    let source = if live { "live" } else { "capture" };
    let mut rows: Vec<V> = vec![];
    let mut bindings = vec![];
    let mut differences = vec![];
    let mut findings = vec![];
    let (mut failed, mut unknown) = (false, false);
    for (i, q) in c.checkpoint.iter().enumerate() {
        let start = rows.len();
        for (j, p) in c.profile.iter().enumerate() {
            let name = format!("{} / {}", q.name, p.name);
            bindings.push(json!([q.name, p.name, q.url_env, q.tokens.get(&p.name)]));
            let mut row = json!({"name":name,"source":source});
            match observe(q, p, root, &c.protocol)
                .and_then(|e| Ok((evaluate(p, &e, &c.protocol)?, e)))
            {
                Err(err) => {
                    unknown = true;
                    row["status"] = json!("unknown");
                    row["summary"] = json!(err);
                }
                Ok(((rules, summary), e)) => {
                    failed |= !rules.is_empty();
                    row["status"] = json!(if rules.is_empty() { "pass" } else { "fail" });
                    row["summary"] = json!(summary);
                    for r in &rules {
                        findings.push(format!("{name} · {r}"))
                    }
                    row["violations"] = json!(rules);
                    row["evidence"] = e;
                }
            }
            if i > 0 {
                differences.push(delta(&rows[rows.len() - c.profile.len()], &row, "route"));
            }
            if j > 0 {
                differences.push(delta(&rows[start], &row, "profile"));
            }
            rows.push(row)
        }
    }
    for d in &differences {
        if let Some(transition @ ("regression" | "recovery")) = d["transition"].as_str() {
            findings.push(format!(
                "{} → {} · {transition}",
                d["from"].as_str().unwrap(),
                d["to"].as_str().unwrap()
            ));
        }
        if let (Some(a), Some(b)) = (d["added"].as_array(), d["removed"].as_array()) {
            if let Some(changed) = d["scope_changed"].as_array() {
                for t in changed {
                    findings.push(format!(
                        "{} → {} · scope changed for {}",
                        d["from"], d["to"], t
                    ))
                }
            }
            findings.push(format!(
                "{} · {} → {} · {} added, {} removed",
                d["axis"].as_str().unwrap(),
                d["from"].as_str().unwrap(),
                d["to"].as_str().unwrap(),
                a.len(),
                b.len()
            ));
        }
    }
    let first = differences.iter().find(|d| d["transition"] == "regression");
    Ok(
        json!({"diagnostic_version":1,"scope":"access","first_observed_regression":first,"policy":{"profiles":c.profile,"protocol":c.protocol,"bindings":bindings},"checkpoints":rows,"differences":differences,"findings":findings,"verdict":if unknown{"inconclusive"}else if failed{"changed"}else{"unchanged"},"contract_failed":if unknown&&!failed{None}else{Some(failed)},"next":"Profile labels are operator supplied. Visibility does not establish execution rights or the cause of a difference."}),
    )
}
pub fn validate_report(v: &V) -> R<()> {
    let profiles: Vec<Profile> =
        serde_json::from_value(v["policy"]["profiles"].clone()).map_err(|_| BAD)?;
    let mode = v["policy"]["protocol"].as_str().ok_or(BAD)?;
    if profiles.is_empty() || v["checkpoints"].as_array().ok_or(BAD)?.len() % profiles.len() != 0 {
        return Err(BAD);
    }
    for (i, r) in v["checkpoints"].as_array().ok_or(BAD)?.iter().enumerate() {
        let p = &profiles[i % profiles.len()];
        let b = &v["policy"]["bindings"][i];
        if b[1] != p.name || r["name"] != format!("{} / {}", b[0].as_str().ok_or(BAD)?, p.name) {
            return Err(BAD);
        }
        if !matches!(r["source"].as_str(), Some("capture" | "live")) {
            return Err(BAD);
        }
        if r["status"] == "unknown" {
            continue;
        }
        let (rules, summary) = evaluate(p, &r["evidence"], mode)?;
        if r["violations"] != json!(rules) || r["summary"] != summary {
            return Err(BAD);
        }
    }
    Ok(())
}

fn rules_for_names(p: &Profile, tools: &Set<&str>) -> Vec<String> {
    let mut rules = vec![];
    if (tools.len() as u64) < p.minimum_tools {
        rules.push("minimum tools".into())
    }
    for t in &p.required {
        if !tools.contains(t.as_str()) {
            rules.push(format!("missing {t}"))
        }
    }
    for t in &p.forbidden {
        if tools.contains(t.as_str()) {
            rules.push(format!("forbidden {t}"))
        }
    }
    rules
}
