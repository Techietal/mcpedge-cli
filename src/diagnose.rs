// Checkpoints are ordered by the operator. Never infer physical topology.
use super::*;
use serde::Deserialize;
use std::{collections::BTreeSet, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Contract {
    version: u8,
    check: String,
    baseline: Option<String>,
    checkpoint: Vec<Point>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Point {
    name: String,
    url_env: Option<String>,
    token_env: Option<String>,
    catalog: Option<String>,
}
pub(super) fn label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 80
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
}
pub(super) fn relative(root: &Path, p: &str) -> R<String> {
    root.join(p)
        .into_os_string()
        .into_string()
        .map_err(|_| "Invalid path")
}
impl Point {
    fn observe(&self, root: &Path, baseline: Option<&baseline::Baseline>) -> R<(V, bool, String)> {
        let mut info = V::Null;
        let result = if let Some(p) = &self.catalog {
            baseline::list(&relative(root, p)?)?
        } else {
            let url = env::var(self.url_env.as_ref().ok_or("Missing endpoint")?)
                .map_err(|_| "Endpoint environment variable missing")?;
            if baseline.is_none() {
                let v = live::challenge(url)?;
                let summary = if v["www_authenticate"] == false {
                    "WWW-Authenticate absent"
                } else if v["ambiguous"] == true {
                    "Ambiguous challenge"
                } else if v["bearer"] != true {
                    "Bearer absent"
                } else if v["resource_metadata"] != true {
                    "resource_metadata absent"
                } else {
                    "Bearer with resource_metadata"
                };
                let pass = v["bearer"] == true
                    && v["resource_metadata"] == true
                    && v["ambiguous"] == false;
                return Ok((v, pass, format!("401 · {summary}")));
            }
            let mut flags = BTreeMap::from([("--direct".into(), url)]);
            if let Some(t) = &self.token_env {
                flags.insert("--direct-token-env".into(), t.clone());
            }
            let (list, meta) = live::inventory(flags)?;
            info = meta;
            list
        };
        let map = catalog(&result)?;
        let data = baseline.ok_or("Missing baseline")?.evaluate(&map, None);
        let d = &data["direct"];
        let summary = format!(
            "{} tools · {} short · {} required missing",
            map.len(),
            d["count_shortfall"],
            d["missing_required"].as_array().map_or(0, Vec::len)
        );
        let mut evidence = d.clone();
        let mut note = summary;
        if info.is_object() {
            note += &format!(
                " · {} · {} page(s) · {} excluded",
                info["protocol"].as_str().unwrap_or(""),
                info["pages"],
                info["excluded"]
            );
            evidence["discovery"] = info;
        }
        Ok((evidence, d["passed"] == true, note))
    }
}

pub fn run(path: &str, live: bool, call: Option<String>) -> R<V> {
    let raw = file(path)?;
    let doc: toml::Table = toml::from_str(&raw).map_err(|_| "Invalid TOML")?;
    if doc.get("check").and_then(|v| v.as_str()) == Some("performance") {
        return performance::run(path, &raw, live, call);
    }
    if call.is_some() {
        return Err("--call requires a live performance contract");
    }
    if doc.get("check").and_then(|v| v.as_str()) == Some("access") {
        return access::run(path, &raw, live);
    }
    let c: Contract =
        toml::from_str(&raw).map_err(|_| "Invalid TOML contract or unsupported fields")?;
    let root = Path::new(path).parent().ok_or("Invalid config path")?;
    if c.version != 1 || !(1..=16).contains(&c.checkpoint.len()) {
        return Err("Expected version 1 with 1 to 16 checkpoints");
    }
    let base = match (c.check.as_str(), c.baseline.as_deref()) {
        ("availability", Some(p)) => Some(baseline::Baseline::load(&relative(root, p)?)?),
        ("challenge", None) => None,
        _ => return Err("Use availability with baseline or challenge without baseline"),
    };
    let mut seen = BTreeSet::new();
    for p in &c.checkpoint {
        if !label(&p.name)
            || !seen.insert(&p.name)
            || p.url_env.is_some() == p.catalog.is_some()
            || p.url_env.iter().chain(&p.token_env).any(|s| !label(s))
            || (p.catalog.is_some() && p.token_env.is_some())
            || (base.is_none() && (p.token_env.is_some() || p.catalog.is_some()))
        {
            return Err(
                "Invalid or duplicate checkpoint. Use one source and no credentials for challenge",
            );
        }
        if p.url_env.is_some() && !live {
            return Err("Review contract and pass --live to allow network access");
        }
    }
    let mut rows = vec![];
    let mut boundaries = vec![];
    let mut findings = vec![];
    let mut incomplete = false;
    let mut failed = false;
    let mut previous: Option<(&str, bool)> = None;
    for p in &c.checkpoint {
        let name = &p.name;
        let source = if p.catalog.is_some() {
            "capture"
        } else {
            "live"
        };
        match p.observe(root, base.as_ref()) {
            Err(e) => {
                incomplete = true;
                previous = None;
                findings.push(format!("{name} inconclusive · {e}"));
                rows.push(json!({"name":name,"source":source,"status":"unknown","summary":e}));
            }
            Ok((evidence, pass, summary)) => {
                if !pass {
                    failed = true;
                    if previous.is_none() {
                        findings.push(format!(
                            "Failure already present at {name}. Earlier cause unknown."
                        ))
                    }
                }
                if let Some((from, before)) = previous {
                    if before != pass {
                        let kind = if pass { "recovery" } else { "regression" };
                        boundaries.push(json!({"from":from,"to":name,"kind":kind}));
                        findings.push(format!("{from} → {name} · {kind}"));
                    }
                }
                previous = Some((name, pass));
                rows.push(json!({"name":name,"source":source,"status":if pass{"pass"}else{"fail"},"summary":summary,"evidence":evidence}));
            }
        }
    }
    let verdict = if incomplete {
        "inconclusive"
    } else if failed {
        "changed"
    } else {
        "unchanged"
    };
    let first = boundaries.iter().find(|b| b["kind"] == "regression");
    Ok(
        json!({"diagnostic_version":1,"policy":{"baseline":base,"bindings":c.checkpoint.iter().map(|p|json!([p.url_env,p.token_env])).collect::<Vec<_>>()},"scope":c.check,"stage":if base.is_some(){"tools/list"}else{"initialize"},"verdict":verdict,"contract_failed":if incomplete&&!failed{None}else{Some(failed)},"checkpoints":rows,"first_observed_regression":first,"boundaries":boundaries,"findings":findings,"next":"Compare equivalent identities, deployments and inputs. Boundaries describe observed contract transitions only."}),
    )
}
