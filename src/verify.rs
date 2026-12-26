// Compare observed violations by rule and location. Never equate a missing check with a repair.
use super::*;
const BAD: &str = "Incomplete or inconsistent diagnostic evidence. Re-run diagnose with this build";
type Issues = BTreeMap<String, V>;
fn issue(
    out: &mut Issues,
    site: &str,
    rule: &str,
    observation: String,
    hypothesis: &str,
    alternative: &str,
    action: &str,
) {
    let id = format!("{site} / {rule}");
    out.insert(id.clone(),json!({"site":site,"rule":rule,"id":id,"observation":observation,"hypothesis":hypothesis,"alternative":alternative,"check":action}));
}
fn inspect(v: &V) -> R<(V, Issues)> {
    if v["diagnostic_version"] != 1 || !v["policy"].is_object() {
        return Err(BAD);
    }
    let mut coverage = vec![];
    let mut out = Issues::new();
    let scope = v["scope"].as_str().ok_or(BAD)?;
    if scope == "access" {
        access::validate_report(v)?;
    }
    let perf = scope == "performance";
    let rows = v[if perf { "boundaries" } else { "checkpoints" }]
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or(BAD)?;
    if v["policy"]["bindings"].as_array().map(Vec::len) != Some(rows.len() + usize::from(perf)) {
        return Err(BAD);
    }
    let mut previous = None;
    let mut incomplete = false;
    for r in rows {
        let name = r["name"].as_str().ok_or(BAD)?;
        let status = r["status"].as_str().ok_or(BAD)?;
        let start = out.len();
        coverage.push(json!([name, r["source"]]));
        if status == "unknown" {
            incomplete = true;
            previous = None;
            continue;
        }
        match scope {
            "access" => {
                let e = &r["evidence"];
                for rule in r["violations"].as_array().ok_or(BAD)? {
                    let rule = rule.as_str().ok_or(BAD)?;
                    let hypothesis = if e["actions"].is_object() {
                        "The declared action manifest differs from the expected permission policy. Confirm grants separately."
                    } else if rule.starts_with("forbidden") || rule == "unexpected catalog" {
                        "Tool visibility is broader than declared. Listing alone does not establish permission to invoke."
                    } else if e["http"] == 401 {
                        "The endpoint challenged this profile. Check credential selection and forwarding."
                    } else if e["http"] == 403 {
                        "The endpoint refused this request. Check gateway and service policy."
                    } else {
                        "The advertised catalog falls short of this profile's declared policy."
                    };
                    issue(&mut out,name,rule,r["summary"].as_str().ok_or(BAD)?.into(),hypothesis,"Deployment differences, client configuration or a stale contract can produce similar results.","Compare this profile across adjacent checkpoints and check effective grants with the operator. No tool invocation was attempted.");
                }
            }
            "availability" => {
                let d = &r["evidence"];
                coverage.push(d["discovery"]["protocol"].clone());
                let missing = d["missing_required"].as_array().ok_or(BAD)?;
                let count = d["observed"].as_u64().ok_or(BAD)?;
                let floor = v["policy"]["baseline"]["minimum"].as_u64().ok_or(BAD)?;
                let short = floor.saturating_sub(count);
                if d["passed"] != (short == 0 && missing.is_empty())
                    || d["count_shortfall"] != short
                {
                    return Err(BAD);
                }
                let suspect=match previous{
 Some("pass")=>"The downstream path may filter the catalog or use a different identity.",
 Some("fail")=>"A catalog failure is also visible upstream. Check the shared deployment first.",
 _=>"The earliest available catalog already violates policy. Check server startup and tool registration."
 };
                let mut add = |rule: &str| {
                    issue(&mut out,name,rule,format!("{count} advertised, minimum {floor}, {} required names absent",missing.len()),suspect,"A different profile, account scope or outdated baseline could produce the same result.","Compare enabled extensions, deployment revision and credentials with the intended profile. Repeat discovery with the same identity.")
                };
                if short > 0 {
                    add("tool count below minimum")
                }
                for t in missing {
                    add(&format!("missing {}", t.as_str().ok_or(BAD)?))
                }
            }
            "challenge" => {
                let d = &r["evidence"];
                if d["http"] != 401 {
                    return Err(BAD);
                }
                let mut rule = None;
                for (k, want, msg) in [
                    ("www_authenticate", true, "WWW-Authenticate absent"),
                    ("ambiguous", false, "ambiguous challenge"),
                    ("bearer", true, "Bearer absent"),
                    ("resource_metadata", true, "resource_metadata absent"),
                ] {
                    if d[k].as_bool().ok_or(BAD)? != want && rule.is_none() {
                        rule = Some(msg)
                    }
                }
                if let Some(reason) = rule {
                    issue(&mut out,name,reason,format!("HTTP 401 · {reason}"),if previous==Some("pass"){"A proxy or authentication layer may replace the upstream challenge."}else{"The observed challenge is already incomplete at this point."},"Separate authentication policies or upstream versions can return different challenges.","Compare unauthenticated 401 responses on both sides of the boundary and check header forwarding.");
                }
            }
            "performance" => {
                let t = &r["latency"];
                let n = t["runs"]
                    .as_u64()
                    .filter(|x| (5..=100).contains(x))
                    .ok_or(BAD)?;
                let stages = t["stages"]
                    .as_array()
                    .filter(|x| matches!(x.len(), 2..=4))
                    .ok_or(BAD)?;
                let samples = t["samples"]
                    .as_array()
                    .filter(|a| a.len() == n as usize)
                    .ok_or(BAD)?;
                let pairs = latency::parse(samples)?;
                if pairs[0].direct.len() != stages.len() {
                    return Err(BAD);
                }
                coverage.push(json!([r["from"], r["to"], n, t["reference_runs"]]));
                for (i, s) in stages.iter().enumerate() {
                    let stage = if pairs[0].modern {
                        latency::MODERN_STAGES[i]
                    } else {
                        latency::STAGES[i]
                    };
                    let over = s["over_limit"].as_u64().filter(|x| *x <= n).ok_or(BAD)?;
                    let limit = s["limit_ms"].as_f64().ok_or(BAD)?;
                    let gap = s["paired_delta"]["median_ms"].as_f64().ok_or(BAD)?;
                    if s["stage"] != stage || s["sustained"] != (over * 5 >= 4 * n) {
                        return Err(BAD);
                    }
                    let gaps: Vec<_> = pairs.iter().map(|p| p.delta(i)).collect();
                    if gaps.iter().filter(|x| **x > limit).count() != over as usize
                        || latency::stats(gaps) != s["paired_delta"]
                    {
                        return Err(BAD);
                    }
                    coverage.push(json!([stage, limit]));
                    if over * 5 >= 4 * n {
                        issue(&mut out,name,stage,format!("{stage} median gap {gap:.2} ms, limit {limit:.2} ms, {over}/{n} over"),"The downstream path adds sustained delay at this stage.","Network distance, connection setup or server load could account for the gap.","Repeat with a known-good reference and compare gateway and origin timestamps.");
                    }
                }
                if v["policy"]["streaming"] == true {
                    let p = &r["progress"];
                    if p["status"] == "unknown" {
                        incomplete = true
                    } else {
                        let limit = v["policy"]["late_ms"].as_f64().ok_or(BAD)?;
                        if performance::progress(samples, limit)? != *p {
                            return Err(BAD);
                        }
                        let counts = p["late_counts"]
                            .as_array()
                            .filter(|a| a.len() >= 2)
                            .ok_or(BAD)?;
                        coverage.push(json!([counts.len(), p["limit_ms"]]));
                        for (i, c) in counts.iter().enumerate() {
                            let late = c.as_u64().filter(|x| *x <= n).ok_or(BAD)?;
                            if late * 5 >= 4 * n {
                                issue(&mut out,name,&format!("progress #{}",i+1),format!("{late}/{n} pairs exceeded {} ms after allowing for completion shift",p["limit_ms"]),"Response buffering or delayed flushing may be holding progress events.","Server scheduling and client-side batching can produce similar timing.","Compare event arrivals on either side. Test with proxy buffering off in isolation, then rerun the same workload.");
                            }
                        }
                    }
                }
            }
            _ => return Err(BAD),
        }
        if status != if out.len() > start { "fail" } else { "pass" } {
            return Err(BAD);
        }
        previous = Some(status);
    }
    if v["contract_failed"]
        != if incomplete && out.is_empty() {
            V::Null
        } else {
            json!(!out.is_empty())
        }
    {
        return Err(BAD);
    }
    if v["verdict"]
        != if incomplete {
            "inconclusive"
        } else if out.is_empty() {
            "unchanged"
        } else {
            "changed"
        }
    {
        return Err(BAD);
    }
    Ok((json!([scope, v["policy"], coverage]), out))
}

fn concise(issues: &Issues) -> Vec<V> {
    let mut result: Vec<V> = vec![];
    for issue in issues.values() {
        if let Some(last) = result.last_mut() {
            if last["site"] == issue["site"]
                && last["hypothesis"] == issue["hypothesis"]
                && last["observation"] == issue["observation"]
            {
                last["id"] = json!(format!(
                    "{}, {}",
                    last["id"].as_str().unwrap(),
                    issue["rule"].as_str().unwrap()
                ));
                continue;
            }
        }
        result.push(issue.clone());
    }
    result
}
pub fn explain(mut v: V) -> R<V> {
    let (_, issues) = inspect(&v)?;
    v["diagnoses"] = json!(concise(&issues));
    Ok(v)
}
fn load(path: &str) -> R<V> {
    serde_json::from_str(&file(path)?).map_err(|_| BAD)
}
// Retain the evidence on passing sides too, without embedding request data.
fn measurements(v: &V) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    for row in v["checkpoints"].as_array().into_iter().flatten() {
        if let (Some(name), Some(summary)) = (row["name"].as_str(), row["summary"].as_str()) {
            values.insert(name.to_owned(), summary.to_owned());
        }
    }
    for row in v["boundaries"].as_array().into_iter().flatten() {
        if let Some(name) = row["name"].as_str() {
            let t = &row["latency"];
            for stage in t["stages"].as_array().into_iter().flatten() {
                let key = format!("{name} / {}", stage["stage"].as_str().unwrap_or(""));
                values.insert(
                    key,
                    format!(
                        "Median gap {:.2} ms · {}/{} over",
                        stage["paired_delta"]["median_ms"]
                            .as_f64()
                            .unwrap_or_default(),
                        stage["over_limit"],
                        t["runs"]
                    ),
                );
            }
            for (i, late) in row["progress"]["late_counts"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
            {
                values.insert(
                    format!("{name} / progress #{}", i + 1),
                    format!("{late}/{} late", t["runs"]),
                );
            }
        }
    }
    values
}
pub fn run(mut flags: BTreeMap<String, String>) -> R<V> {
    let before = load(&flags.remove("--against").ok_or("Missing --against")?)?;
    let (policy, old) = inspect(&before)?;
    if before["verdict"] == "inconclusive" {
        return Err("Before evidence incomplete. No fix verified");
    }
    let after = match (flags.remove("--after"), flags.remove("--config")) {
        (Some(path), None) if flags.is_empty() => load(&path)?,
        (None, Some(config)) => {
            let live = flags.remove("--live").is_some();
            let call = flags.remove("--call");
            if !flags.is_empty() || json!(call) != before["policy"]["call"] {
                return Err("Unexpected options or changed tool");
            }
            diagnose::run(&config, live, call)?
        }
        _ => return Err("Use --after FILE or --config CONTRACT"),
    };
    let (current, new) = inspect(&after)?;
    if after["verdict"] == "inconclusive" {
        return Err("After evidence incomplete. No fix verified");
    }
    if before["scope"] == "access" {
        for (a, b) in before["checkpoints"]
            .as_array()
            .ok_or(BAD)?
            .iter()
            .zip(after["checkpoints"].as_array().ok_or(BAD)?)
        {
            let (x, y) = (&a["evidence"]["protocol"], &b["evidence"]["protocol"]);
            if x.is_string() && y.is_string() && x != y {
                return Err("Discovery protocol changed. No fix verified");
            }
        }
    }
    if policy != current {
        return Err(
            "Scope, checkpoint order, workload, coverage or policy changed. No fix verified",
        );
    }
    let mut groups = BTreeMap::<&str, Vec<String>>::from([
        ("resolved", vec![]),
        ("persistent", vec![]),
        ("introduced", vec![]),
    ]);
    for k in old.keys() {
        let key = if new.contains_key(k) {
            "persistent"
        } else {
            "resolved"
        };
        groups.get_mut(key).unwrap().push(k.clone());
    }
    for k in new.keys().filter(|k| !old.contains_key(*k)) {
        groups.get_mut("introduced").unwrap().push(k.clone());
    }
    let outcome = if !groups["introduced"].is_empty() {
        "regressed"
    } else if !new.is_empty() {
        if groups["resolved"].is_empty() {
            "persistent"
        } else {
            "partial"
        }
    } else if old.is_empty() {
        "clean"
    } else {
        "fixed"
    };
    let mut findings = vec![format!("Verification · {outcome}")];
    for (key, ids) in &groups {
        for id in ids {
            findings.push(format!("{key} · {id}"))
        }
    }
    Ok(
        json!({"verification_version":1,"scope":"fix verification","outcome":outcome,"verdict":if new.is_empty(){"unchanged"}else{"changed"},"findings":findings,"changes":groups,"measurements":{"before":measurements(&before),"after":measurements(&after)},"before":old,"after":new,"diagnoses":concise(&new),"next":"Only the compared checks are covered. Confirm identity, workload and deployment equivalence separately."}),
    )
}
pub fn show(v: &V) {
    for d in v["diagnoses"].as_array().into_iter().flatten() {
        for k in ["id", "observation", "hypothesis", "alternative", "check"] {
            println!("  {k} · {}", d[k].as_str().unwrap_or(""))
        }
    }
}
