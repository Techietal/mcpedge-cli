use serde_json::{json, Value as V};
use std::{collections::BTreeMap, env, io::Read, process::ExitCode};
mod access;
mod baseline;
mod diagnose;
mod latency;
mod live;
mod oauth;
mod performance;
mod protocol;
mod report;
mod trace;
mod verify;
type R<T> = Result<T, &'static str>;
const METHODS: [&str; 3] = ["initialize", "tools/list", "tools/call"];
const HELP: &str = concat!(
    "MCPedge ",
    env!("CARGO_PKG_VERSION"),
    r#"  |  Compare MCP deployment paths

  mcpedge verify --against BEFORE.json (--after AFTER.json | --config CONTRACT.toml [--live] [--call TOOL]) [--json]
  mcpedge diagnose --config CONTRACT.toml [--live] [--call READ_ONLY_TOOL] [--json]

  mcpedge report [--title TEXT] [--subtitle TEXT] [--label NAME --note TEXT] RESULT.json ... [--output FILE]
  mcpedge analyze DIRECT.jsonl ROUTE.jsonl
  mcpedge oauth --direct URL --remote URL
  mcpedge compare --direct URL --remote URL [--call TOOL --args-file FILE] [--runs N]
  mcpedge latency PAIRS.jsonl [--latency-baseline PRIOR.jsonl]
  mcpedge inventory --direct URL [--protocol auto|modern|legacy] [--direct-token-env NAME]
  mcpedge snapshot LIST.json > baseline.json
  mcpedge snapshot --direct URL [--direct-token-env NAME]
  mcpedge check --direct URL --baseline FILE [--direct-token-env NAME]
  mcpedge check DIRECT.json [ROUTE.json] --baseline FILE
  mcpedge demo

access    Use diagnose with check="access" to compare profile catalogs or action manifests.
report    Render JSON or JSONL results as self-contained HTML. Defaults to stdout.
analyze   Read paired mcpsnoop HTTP traces locally. No replay.
oauth     Compare unauthenticated challenges and same-origin discovery.
compare   Initialize and list tools on each endpoint. --call executes the
          named tool ONCE ON EACH endpoint PER RUN. Use a harmless canary only.
          Optional --direct-token-env NAME and --remote-token-env NAME.
latency   Summarize 5-100 paired observations or a previous JSON report.
demo      Compare two embedded synthetic captures with delayed progress.

snapshot  Print a minimum contract from a trusted tools/list result.
check     Test one or two tools/list results against that contract.

Options   --protocol MODE    auto (default), modern or legacy for live inventory, snapshot, check and compare
          --baseline FILE     Check availability in compare, analyze or check
          --json              Machine-readable report
          --late-ms N         Excess event lateness (default 70)
          --slow-ms N         Call slowdown or repeated stage tolerance (default 100)
          --runs N            5-100 fresh pairs with alternating first endpoint
          --latency-baseline FILE  Prior paired timings for the same workload
          --init-ms N, --notify-ms N, --list-ms N, --call-ms N  Stage tolerances
          --require-progress  Inconclusive if fewer than two matched updates

Exit      0 no selected change   1 difference   2 incomplete or invalid input"#
);

#[derive(Default)]
struct Step {
    fallback: bool,
    legacy: Option<&'static str>,
    params: V,
    status: u16,
    auth: Option<oauth::Challenge>,
    mime: String,
    result: Option<V>,
    progress: Vec<(V, f64)>,
    ms: f64,
}
struct Opt {
    late: f64,
    slow: f64,
    require: bool,
    baseline: Option<baseline::Baseline>,
}
fn file(path: &str) -> R<String> {
    let mut s = String::new();
    std::fs::File::open(path)
        .map_err(|_| "Cannot open input file")?
        .take(16_777_217)
        .read_to_string(&mut s)
        .map_err(|_| "Cannot read UTF-8 file")?;
    if s.len() > 16_777_216 {
        return Err("File exceeds 16 MiB");
    }
    Ok(s)
}
fn catalog(v: &V) -> R<BTreeMap<&str, &V>> {
    if !v["nextCursor"].is_null() {
        return Err("Paginated tool list. Supply a single-page fixture");
    }
    let mut out = BTreeMap::new();
    for t in v["tools"].as_array().ok_or("Expected a tool list")? {
        if out
            .insert(
                t["name"]
                    .as_str()
                    .filter(|s| baseline::valid_name(s))
                    .ok_or("Missing or invalid tool name")?,
                t,
            )
            .is_some()
        {
            return Err("Duplicate tool name");
        }
    }
    Ok(out)
}
fn content(v: &V) -> R<Vec<V>> {
    let mut a = v["content"]
        .as_array()
        .ok_or("Missing content array")?
        .clone();
    for b in &mut a {
        if b["type"] == "text" {
            let t = b["text"].as_str().ok_or("Malformed text block")?;
            if let Ok(x) = serde_json::from_str::<V>(t) {
                if x.is_object() || x.is_array() {
                    b["text"] = x
                }
            }
        }
    }
    Ok(a)
}
fn diff(i: usize, a: &Step, b: &Step, o: &Opt) -> R<Option<V>> {
    if a.params != b.params {
        return Err("Different request parameters or client profiles");
    }
    if let Some(v) = oauth::challenge_diff(METHODS[i], a, b) {
        return Ok(Some(v));
    }
    if a.status == 401 && b.status == 401 && a.mime == b.mime {
        if let (Some(l), Some(r)) = (&a.auth, &b.auth) {
            return Ok(Some(
                json!({"verdict":"inconclusive","stage":METHODS[i],"reason":"Both paths returned HTTP 401. No authenticated RPC result to compare.","evidence":{"direct":l.summary(),"route":r.summary()},"next":"Run oauth to compare discovery or supply authorized bearer tokens to compare."}),
            ));
        }
        return Err("Both paths returned 401. Capture WWW-Authenticate on both paths, including explicit absence.");
    }
    let mut issues = Vec::new();
    let mut hint = None;
    let mut details = json!({});
    if a.status != b.status
        || (a.mime != b.mime && (a.result.is_none() || b.result.is_none()))
        || a.result.is_some() != b.result.is_some()
    {
        issues.push("response envelope changed");
        details = json!({"http":[a.status,b.status],"media":[a.mime,b.mime],"has_result":[a.result.is_some(),b.result.is_some()]});
    } else {
        let x = a
            .result
            .as_ref()
            .ok_or("Both paths lack a successful RPC result")?;
        let y = b.result.as_ref().unwrap();
        match i {
            0 => {
                if x != y {
                    issues.push("negotiation changed")
                }
            }
            1 => {
                let u = catalog(x)?;
                let v = catalog(y)?;
                let removed = u.keys().filter(|k| !v.contains_key(**k)).count();
                let added = v.keys().filter(|k| !u.contains_key(**k)).count();
                let changed = u
                    .iter()
                    .filter(|(k, t)| v.get(**k).is_some_and(|s| s != *t))
                    .count();
                if removed + added > 0 {
                    issues.push("tool set changed")
                }
                if changed > 0 {
                    issues.push("definition changed")
                }
                details = json!({"removed":removed,"added":added,"changed":changed});
                if let Some(base) = &o.baseline {
                    let report = base.evaluate(&u, Some(&v));
                    if report["failed_on"] != "neither" {
                        issues.push("tool availability below baseline");
                        hint = Some(baseline::advice(&report));
                    }
                    details["baseline"] = report;
                }
            }
            _ => {
                let e = |r: &V| {
                    r.get("isError")
                        .unwrap_or(&V::Bool(false))
                        .as_bool()
                        .ok_or("Malformed isError")
                };
                let (s, t) = (e(x)?, e(y)?);
                if s != t {
                    issues.push("error flag changed")
                } else if s {
                    return Err("Both tools reported errors");
                }
                let (l, r) = (content(x)?, content(y)?);
                if l != r {
                    issues.push(if l.iter().chain(&r).all(|b| b["type"] == "text") {
                        "text channel changed"
                    } else {
                        "content blocks changed"
                    })
                }
                let (p, q) = (x.get("structuredContent"), y.get("structuredContent"));
                if p.is_some() != q.is_some() {
                    issues.push("structured content added or lost")
                } else if p != q {
                    issues.push("structured value changed")
                }
                let mut late = None;
                // Subtract overall slowdown to isolate progress compressed toward the final result.
                if a.progress
                    .iter()
                    .map(|s| &s.0)
                    .ne(b.progress.iter().map(|s| &s.0))
                {
                    issues.push("progress sequence changed")
                } else if a.progress.len() >= 2 {
                    late = a
                        .progress
                        .iter()
                        .zip(&b.progress)
                        .position(|(p, q)| q.1 - p.1 - (b.ms - a.ms) > o.late)
                        .map(|n| n + 1);
                    if late.is_some() {
                        issues.push("progress bunched near completion")
                    }
                } else if o.require && issues.is_empty() {
                    return Err("Fewer than two matched progress updates");
                }
                if b.ms - a.ms > o.slow {
                    issues.push("completion slower")
                }
                details = json!({"content_blocks":[l.len(),r.len()],"structured_equal":p==q,"first_late_update":late,"timing":timing(a,b)});
            }
        }
    }
    Ok(if issues.is_empty() {
        None
    } else {
        Some(
            json!({"verdict":"changed","stage":METHODS[i],"findings":issues,"evidence":details,"next":hint.unwrap_or(match i{
            0=>"Compare status, media type, protocol and capabilities before examining tools.",
            1=>"Check route policy, scopes and tool definitions before comparing calls.",
            _ if issues.iter().any(|s|s.contains("progress"))=>"Compare notification timing at each hop. Repeat with buffering disabled.",
            _=>"Repeat with identical stable inputs. Inspect both result channels and the error flag."
            })}),
        )
    })
}
fn timing(a: &Step, b: &Step) -> V {
    let t = |x: &Step| json!({"completion_ms":x.ms,"updates_ms":x.progress.iter().map(|p|p.1).collect::<Vec<_>>()});
    json!({"direct":t(a),"route":t(b),"enough_updates":a.progress.len()>=2&&b.progress.len()>=2})
}
fn same(a: &Step, b: &Step, called: bool) -> V {
    json!({"verdict":"unchanged","scope":if called{"through tools/call"}else{"through tools/list only"},"timing":if called{timing(a,b)}else{V::Null}})
}
fn run(mut args: Vec<String>) -> R<V> {
    let cmd = args.remove(0);
    let mut opts = BTreeMap::new();
    let mut pos = vec![];
    let mut it = args.into_iter();
    while let Some(k) = it.next() {
        if !k.starts_with("--") {
            pos.push(k);
            continue;
        }
        let v = if k == "--require-progress" || k == "--live" {
            "true".into()
        } else {
            it.next()
                .filter(|v| !v.starts_with("--"))
                .ok_or("Missing flag value")?
        };
        if opts.insert(k, v).is_some() {
            return Err("Duplicate flag");
        }
    }
    let number = |x: Option<String>, d: f64| {
        x.map_or(Ok(d), |s| {
            s.parse::<u32>()
                .map(f64::from)
                .map_err(|_| "Invalid threshold")
        })
    };
    if cmd == "verify" && pos.is_empty() {
        return verify::run(opts);
    }
    if cmd == "diagnose" && pos.is_empty() {
        let path = opts
            .remove("--config")
            .ok_or("Expected --config CONTRACT.toml")?;
        let live = opts.remove("--live").is_some();
        let call = opts.remove("--call");
        if !opts.is_empty() {
            return Err("Unknown diagnostic option");
        }
        return verify::explain(diagnose::run(&path, live, call)?);
    }
    if cmd == "oauth" && pos.is_empty() {
        return live::oauth_probe(opts);
    }
    if cmd == "inventory" && pos.is_empty() {
        let (list, mut info) = live::inventory(opts)?;
        info["tools"] = json!(catalog(&list)?.into_keys().collect::<Vec<_>>());
        info["verdict"] = json!("unchanged");
        info["scope"] = json!("catalog inventory");
        return Ok(info);
    }
    if cmd == "snapshot" {
        let list = match pos.as_slice() {
            [path] if opts.is_empty() => baseline::list(path)?,
            [] => live::discover(opts)?,
            _ => return Err("Supply a tools/list file or --direct URL"),
        };
        return baseline::snapshot(&list);
    }
    if cmd == "latency" && pos.len() == 1 {
        let slow = number(opts.remove("--slow-ms"), 100.)?;
        return latency::offline(&pos[0], opts, slow);
    }
    let base = opts
        .remove("--baseline")
        .map(|p| baseline::Baseline::load(&p))
        .transpose()?;
    if cmd == "check" {
        let base = base.ok_or("check requires --baseline FILE")?;
        return match pos.as_slice() {
            [] => base.check(&live::discover(opts)?, None),
            [a] if opts.is_empty() => base.check(&baseline::list(a)?, None),
            [a, b] if opts.is_empty() => base.check(&baseline::list(a)?, Some(&baseline::list(b)?)),
            _ => Err("Supply one or two tools/list files or --direct URL"),
        };
    }
    if base.is_some() && !matches!(cmd.as_str(), "compare" | "analyze") {
        return Err("Unexpected baseline option");
    }
    let o = Opt {
        baseline: base,
        late: number(opts.remove("--late-ms"), 70.)?,
        slow: number(opts.remove("--slow-ms"), 100.)?,
        require: opts.remove("--require-progress").is_some(),
    };
    match cmd.as_str() {
        "compare" if pos.is_empty() => live::run(opts, o),
        "demo" if opts.is_empty() && pos.is_empty() => trace::run(
            include_str!("../examples/direct.jsonl"),
            include_str!("../examples/partial.jsonl"),
            &o,
        ),
        "analyze" if opts.is_empty() && pos.len() == 2 => {
            trace::run(&file(&pos[0])?, &file(&pos[1])?, &o)
        }
        _ => Err("Invalid arguments. Run mcpedge --help"),
    }
}
fn main() -> ExitCode {
    let mut args: Vec<_> = env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|x| x == "--help" || x == "-h") {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    if args == ["--version"] {
        println!("mcpedge {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if args[0] == "report" {
        return match report::run(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("mcpedge report: {e}");
                ExitCode::from(2)
            }
        };
    }
    let machine = args.iter().any(|x| x == "--json");
    args.retain(|x| x != "--json");
    let res = if args.is_empty() {
        Err("Missing command")
    } else {
        run(args)
    };
    let v = res.unwrap_or_else(|s| json!({"verdict":"inconclusive","reason":s}));
    if v["version"] == 1 && v.get("required_tools").is_some() {
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
        return ExitCode::SUCCESS;
    }
    let code = match v["verdict"].as_str() {
        Some("unchanged") => 0,
        Some("changed") => 1,
        _ => 2,
    };
    if machine || v["scope"] == "catalog inventory" {
        println!("{v}")
    } else {
        println!(
            "MCPedge   {}   {}",
            v["outcome"]
                .as_str()
                .unwrap_or(["NO SELECTED CHANGE", "DIFFERENCE", "INCONCLUSIVE"][code]),
            v["stage"].as_str().or(v["scope"].as_str()).unwrap_or("")
        );
        if let Some(p) = v.get("protocols") {
            println!("  Protocols {p}");
        }
        if let Some(p) = v.get("catalog_pages") {
            println!(
                "  Catalog pages {p}   Excluded tools {}",
                v["excluded_tools"]
            );
        }
        if let Some(n) = v.get("stopped_at_run") {
            println!("  Stopped on pair {n} of {}", v["runs_requested"]);
        }
        verify::show(&v);
        latency::show(&v);
        if v["scope"] == "performance" {
            for edge in v["boundaries"].as_array().into_iter().flatten() {
                println!(
                    "  {} · {}",
                    edge["name"].as_str().unwrap_or(""),
                    edge["status"].as_str().unwrap_or("")
                );
                latency::show(&edge["latency"]);
                if let Some(counts) = edge["progress"].get("late_counts") {
                    println!("  Late pairs per update {counts}")
                }
            }
        }
        if let Some(rows) = v["checkpoints"].as_array() {
            for row in rows {
                println!(
                    "  {}  {}  {}",
                    row["name"].as_str().unwrap_or(""),
                    row["status"].as_str().unwrap_or(""),
                    row["summary"].as_str().unwrap_or("")
                )
            }
        }
        if let Some(arr) = v["findings"].as_array() {
            for s in arr {
                println!("  • {}", s.as_str().unwrap())
            }
        }
        if let Some(s) = v["evidence"]["first_late_update"].as_u64() {
            println!("  First late update   #{s}")
        }
        let time = v.get("timing").unwrap_or(&v["evidence"]["timing"]);
        for k in ["direct", "route"] {
            if let Some(x) = time.get(k) {
                println!(
                    "  {k:7}   progress {} ms   finish {} ms",
                    x["updates_ms"], x["completion_ms"]
                )
            }
        }
        if time["enough_updates"] == false {
            println!("  Progress timing inconclusive. Fewer than two updates.")
        }
        if let Some(e) = v["evidence"].as_object() {
            for (k, s) in e {
                if k == "baseline" {
                    println!(
                        "  Minimum {} tools, {} explicitly required",
                        s["minimum_tools"], s["required_count"]
                    );
                    for side in ["direct", "route"] {
                        if let Some(row) = s.get(side) {
                            println!(
                                "  {side:7}   {} observed, {} below minimum, missing {}",
                                row["observed"], row["count_shortfall"], row["missing_required"]
                            );
                        }
                    }
                } else if k != "first_late_update" && k != "timing" {
                    println!("  {k}  {s}")
                }
            }
        }
        for k in ["reason", "next"] {
            if let Some(s) = v[k].as_str() {
                println!("\n{s}")
            }
        }
    }
    ExitCode::from(code as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: &str = include_str!("../examples/direct.jsonl");
    fn options() -> Opt {
        Opt {
            late: 70.,
            slow: 100.,
            require: true,
            baseline: None,
        }
    }
    #[test]
    fn late() {
        for (b, n) in [
            (include_str!("../examples/batch.jsonl"), 1),
            (include_str!("../examples/partial.jsonl"), 2),
        ] {
            assert_eq!(
                trace::run(A, b, &options()).unwrap()["evidence"]["first_late_update"],
                n
            );
        }
    }
    #[test]
    fn fixed() {
        assert_eq!(
            trace::run(A, include_str!("../examples/fixed.jsonl"), &options()).unwrap()["verdict"],
            "unchanged"
        );
    }
    #[test]
    fn slow() {
        assert_eq!(
            trace::run(A, include_str!("../examples/shift.jsonl"), &options()).unwrap()["findings"],
            json!(["completion slower"])
        );
    }
    #[test]
    fn opaque() {
        let v = trace::run(
            include_str!("../examples/result.jsonl"),
            include_str!("../examples/opaque.jsonl"),
            &Opt {
                require: false,
                ..options()
            },
        )
        .unwrap();
        assert_eq!(v["findings"], json!(["text channel changed"]));
        assert_eq!(v["evidence"]["structured_equal"], true);
        assert!(!v.to_string().contains("sample: completed"));
    }
    #[test]
    fn incomplete() {
        assert!(trace::run(
            A,
            &A.lines().take(11).collect::<Vec<_>>().join("\n"),
            &options()
        )
        .is_err());
    }
    #[test]
    fn malformed() {
        assert!(trace::run("{}", A, &options()).is_err());
    }
    #[test]
    fn unmatched() {
        assert!(trace::run(
            A,
            &A.replace(r#""arguments":{}"#, r#""arguments":{"n":1}"#),
            &options()
        )
        .is_err());
    }
    #[test]
    fn token_renumbering() {
        let b = A.replace("\"lab\"", "\"rotated\"");
        assert_eq!(
            trace::run(A, &b, &options()).unwrap()["verdict"],
            "unchanged"
        );
    }
}
