// One independent paired window per adjacent boundary. Do not sum these gaps.
use super::*;
use diagnose::{label, relative};
use serde::Deserialize;
use std::{collections::BTreeSet, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    version: u8,
    check: String,
    checkpoint: Vec<Point>,
    runs: Option<usize>,
    slow_ms: Option<u32>,
    late_ms: Option<u32>,
    streaming: Option<bool>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Point {
    name: String,
    url_env: Option<String>,
    token_env: Option<String>,
    pairs: Option<String>,
    reference: Option<String>,
}

pub(super) fn progress(rows: &[V], limit: f64) -> R<V> {
    let mut counts = Vec::new();
    for row in rows {
        let u = row["updates_ms"]
            .as_array()
            .filter(|v| v.len() == 2)
            .ok_or("No paired progress evidence")?;
        let mut times = vec![];
        for (i, key) in ["direct", "route"].iter().enumerate() {
            let end = row[*key][if row["modern"] == true { 2 } else { 3 }]
                .as_f64()
                .ok_or("Missing call timing")?;
            let updates = u[i]
                .as_array()
                .filter(|a| (2..=1024).contains(&a.len()))
                .ok_or("Need 2 to 1024 matched progress events")?;
            let mut last = 0.;
            let mut values = vec![];
            for x in updates {
                let ms = x
                    .as_f64()
                    .filter(|t| *t >= last && *t <= end)
                    .ok_or("Invalid progress timing")?;
                last = ms;
                values.push(ms)
            }
            if counts.is_empty() {
                counts.resize(values.len(), 0usize)
            }
            if counts.len() != values.len() {
                return Err("Progress counts differ");
            }
            times.push((end, values))
        }
        let shift = times[1].0 - times[0].0;
        for (i, c) in counts.iter_mut().enumerate() {
            let delay = times[1].1[i] - times[0].1[i];
            if delay > limit && delay - shift > limit {
                *c += 1
            }
        }
    }
    let first = counts
        .iter()
        .position(|c| c * 5 >= rows.len() * 4)
        .map(|i| i + 1);
    Ok(
        json!({"first_late_update":first,"late_counts":counts,"limit_ms":limit,"status":if first.is_some(){"bunched"}else{"pass"}}),
    )
}

fn window(root: &Path, a: &Point, b: &Point, c: &Config, call: Option<&str>) -> R<V> {
    let slow = c.slow_ms.unwrap_or(100) as f64;
    let mut flags = BTreeMap::new();
    if let Some(p) = &b.reference {
        flags.insert("--latency-baseline".into(), relative(root, p)?);
    }
    if let Some(p) = &b.pairs {
        let rows = latency::rows(&relative(root, p)?)?;
        let mut report =
            latency::Policy::parse(&mut flags, slow)?.report(&latency::parse(&rows)?)?;
        for (sample, raw) in report["samples"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .zip(rows)
        {
            if c.streaming == Some(true) {
                sample["updates_ms"] = raw["updates_ms"].clone();
            }
        }
        return Ok(report);
    }
    for (prefix, p) in [("direct", a), ("remote", b)] {
        let url = env::var(p.url_env.as_ref().ok_or("Missing URL binding")?)
            .map_err(|_| "Endpoint environment variable missing")?;
        flags.insert(format!("--{prefix}"), url);
        if let Some(k) = &p.token_env {
            flags.insert(format!("--{prefix}-token-env"), k.clone());
        }
    }
    flags.insert("--runs".into(), c.runs.unwrap_or(5).to_string());
    if let Some(tool) = call {
        flags.insert("--call".into(), tool.into());
    }
    let o = Opt {
        late: f64::INFINITY,
        slow,
        require: false,
        baseline: None,
    };
    let v = live::measure(flags, o, true)?;
    if v["latency_version"] != 1 {
        return Err("Incomplete pair or response mismatch. Run compare on this boundary");
    }
    Ok(v)
}

pub fn run(path: &str, raw: &str, live: bool, call: Option<String>) -> R<V> {
    let c: Config = toml::from_str(raw).map_err(|_| "Invalid performance contract")?;
    let root = Path::new(path).parent().ok_or("Invalid contract path")?;
    let points = &c.checkpoint;
    if c.version != 1
        || c.check != "performance"
        || !(2..=16).contains(&points.len())
        || !(5..=100).contains(&c.runs.unwrap_or(5))
    {
        return Err("Expected version 1, 2–16 checkpoints and 5–100 pairs");
    }
    let online = points[0].url_env.is_some();
    let stream = c.streaming.unwrap_or(false);
    if online && !live
        || !online && (call.is_some() || c.runs.is_some())
        || online && stream && call.is_none()
        || call.as_deref().is_some_and(|s| !baseline::valid_name(s))
        || !stream && c.late_ms.is_some()
    {
        return Err(
            "Check --live, --call and streaming settings. Offline pair counts come from files",
        );
    }
    let mut names = BTreeSet::new();
    for (i, p) in points.iter().enumerate() {
        if !label(&p.name)
            || !names.insert(&p.name)
            || online != p.url_env.is_some()
            || p.pairs.is_some() != (!online && i > 0)
            || i == 0 && p.reference.is_some()
            || !online && p.token_env.is_some()
            || p.url_env.iter().chain(&p.token_env).any(|k| !label(k))
        {
            return Err("Invalid performance checkpoint or mixed live and offline inputs");
        }
    }
    let mut edges = vec![];
    let mut findings = vec![];
    let (mut unknown, mut failed) = (false, false);
    for pair in points.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        let name = format!("{} → {}", a.name, b.name);
        let mut edge = json!({"from":a.name,"to":b.name,"name":name,"source":if online{"live"}else{"capture"}});
        let mut issues = vec![];
        let mut missing = None;
        match window(root, a, b, &c, call.as_deref()) {
            Err(e) => missing = Some(e),
            Ok(mut v) => {
                for s in v["stages"].as_array().unwrap() {
                    if s["sustained"] == true {
                        issues.push(format!(
                            "{} over limit in {}/{} pairs",
                            s["stage"].as_str().unwrap(),
                            s["over_limit"],
                            v["runs"]
                        ))
                    }
                }
                if stream {
                    match progress(
                        v["samples"].as_array().unwrap(),
                        c.late_ms.unwrap_or(70) as f64,
                    ) {
                        Ok(s) => {
                            if let Some(i) = s["first_late_update"].as_u64() {
                                issues.push(format!("Progress bunched from update #{i}"))
                            }
                            edge["progress"] = s;
                        }
                        Err(e) => {
                            edge["progress"] = json!({"status":"unknown","reason":e});
                            missing = Some(e)
                        }
                    }
                }
                if !edge["progress"]["late_counts"].is_array() {
                    for s in v["samples"].as_array_mut().unwrap() {
                        s.as_object_mut().unwrap().remove("updates_ms");
                    }
                }
                edge["latency"] = v;
            }
        }
        let bad = !issues.is_empty();
        failed |= bad;
        if let Some(e) = missing {
            unknown = true;
            issues.push(format!("Inconclusive · {e}"))
        }
        for issue in &issues {
            findings.push(format!("{name} · {issue}"))
        }
        edge["status"] = json!(if bad {
            "fail"
        } else if missing.is_some() {
            "unknown"
        } else {
            "pass"
        });
        edge["summary"] = json!(if issues.is_empty() {
            "Within selected limits".into()
        } else {
            issues.join(" · ")
        });
        edges.push(edge)
    }
    let first = edges
        .iter()
        .find(|e| e["status"] == "fail")
        .map(|e| json!({"from":e["from"],"to":e["to"],"kind":"regression"}));
    Ok(
        json!({"diagnostic_version":1,"policy":{"call":call,"streaming":stream,"late_ms":c.late_ms.unwrap_or(70),"slow_ms":c.slow_ms.unwrap_or(100),"bindings":points.iter().map(|p|json!([p.url_env,p.token_env])).collect::<Vec<_>>()},"scope":"performance","verdict":if unknown{"inconclusive"}else if failed{"changed"}else{"unchanged"},"contract_failed":if unknown&&!failed{None}else{Some(failed)},"boundaries":edges,"first_observed_regression":first,"findings":findings,"next":"Each adjacent pair was measured independently. Check network and workload differences before assigning a cause."}),
    )
}
