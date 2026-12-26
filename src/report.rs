// Static rendering. Input strings are text only. Never embed the original JSON.
use super::*;
use std::fmt::Write;
use std::io::Write as IoWrite;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn txt(v: &V) -> String {
    esc(v.as_str().unwrap_or("—"))
}
fn n(v: &V) -> R<u64> {
    v.as_u64().ok_or("Missing or invalid report count")
}
fn num(v: &V) -> R<f64> {
    v.as_f64()
        .filter(|a| a.abs() <= 1e11)
        .ok_or("Missing or invalid timing")
}
fn badge(class: &str, s: &str) -> String {
    format!("<span class='tag {class}'>{s}</span>")
}
fn advice(s: &str) -> String {
    format!(
        "<aside class='advice'><strong>Next check</strong>{}</aside>",
        esc(s)
    )
}
fn table(h: &[&str]) -> String {
    let mut s = String::from("<div class='scroll' tabindex='0'><table><thead><tr>");
    for k in h {
        write!(s, "<th scope='col'>{}</th>", esc(k)).unwrap()
    }
    s + "</tr></thead><tbody>"
}
const END: &str = "</tbody></table></div>";
fn verdict(v: &V) -> R<String> {
    Ok(match v["verdict"].as_str() {
        Some("changed") => badge("bad", "Difference"),
        Some("unchanged") => badge("ok", "No selected change"),
        Some("inconclusive") => badge("warn", "Inconclusive"),
        _ => return Err("Expected MCPedge diagnostic JSON with a verdict"),
    })
}
fn availability(v: &V) -> R<String> {
    let minimum = n(&v["minimum_tools"])?;
    let mut lanes = String::new();
    let mut missing = String::new();
    for side in ["direct", "route"] {
        if side == "route" && v.get(side).is_none() {
            continue;
        }
        let row = &v[side];
        let count = n(&row["observed"])?;
        let short = n(&row["count_shortfall"])?;
        let list = row["missing_required"]
            .as_array()
            .ok_or("Missing tool evidence")?;
        let label = if side == "direct" { "Direct" } else { "Route" };
        let pct = 100. * count as f64 / minimum.max(count).max(1) as f64;
        let status = if short > 0 {
            format!("{short} short")
        } else if !list.is_empty() {
            "Missing tools".into()
        } else {
            "Met".into()
        };
        write!(lanes,"<div class='lane'><strong>{label}</strong><div class='track'><b style='width:{pct:.2}%'></b></div><span><b>{count}</b> observed</span><strong>{status}</strong></div>").unwrap();
        if !list.is_empty() {
            let both = v["direct"]["missing_required"] == v["route"]["missing_required"];
            if both && side == "route" {
                continue;
            }
            let where_ = if both { "both paths" } else { side };
            write!(
                missing,
                "<h3>Missing on {where_} · {}</h3><div class='chips'>",
                list.len()
            )
            .unwrap();
            for tool in list {
                write!(missing, "<code>{}</code>", txt(tool)).unwrap()
            }
            missing.push_str("</div>");
        }
    }
    let mut s=format!("<div class='flow'><strong>Minimum {minimum}</strong><div class='branch'></div><div>{lanes}</div></div>{missing}");
    if v["direct_only_names"] == 0 && v["route_only_names"] == 0 {
        s.push_str("<p>Both catalogs contain the same tool names.</p>")
    }
    Ok(s)
}
fn latency(v: &V) -> R<String> {
    let stages = v["stages"]
        .as_array()
        .filter(|a| matches!(a.len(), 2..=4))
        .ok_or("Invalid latency stages")?;
    let runs = n(&v["runs"])?;
    let refs = n(&v["reference_runs"])?;
    let mut s=format!("<h3>Route latency · milliseconds</h3><p>{runs} pairs · {refs} reference pairs · {}% of pairs must exceed the limit for a sustained finding.</p><div class='chart'><div class='legend'><span>Median</span><span>95th percentile</span></div>",n(&v["minimum_exceedance_percent"])?);
    let mut max = 1f64;
    for row in stages {
        max = max.max(num(&row["route"]["p95_ms"])?);
    }
    for r in stages {
        let m = num(&r["route"]["median_ms"])?;
        let p = num(&r["route"]["p95_ms"])?;
        if m < 0. || p < m {
            return Err("Invalid latency range");
        }
        write!(s,"<div class='barrow'><strong>{}</strong><div class='bar' aria-hidden='true'><b style='width:{:.3}%'></b><i style='width:{:.3}%'></i></div><span>{m:.2} / {p:.2}</span></div>",txt(&r["stage"]),100.*m/max,100.*p/max).unwrap();
    }
    s.push_str("</div><h3>Paired comparisons · milliseconds</h3>");
    s += &table(&[
        "Stage",
        "Direct",
        "Route",
        "Gap",
        "Prior gap",
        "Change",
        "Limit",
        "Over limit",
    ]);
    for r in stages {
        let opt = |f: &str, sign: bool| -> String {
            r[f].as_f64()
                .map(|x| {
                    if sign {
                        format!("{x:+.2}")
                    } else {
                        format!("{x:.2}")
                    }
                })
                .unwrap_or("—".into())
        };
        let over = n(&r["over_limit"])?;
        let class = if over > 0 { "hot" } else { "" };
        write!(s,"<tr><td>{}</td><td>{:.2}</td><td>{:.2}</td><td>{:.2}</td><td>{}</td><td>{}</td><td>{:.2}</td><td class='{class}'>{over} / {runs}</td></tr>",txt(&r["stage"]),num(&r["direct"]["median_ms"])?,num(&r["route"]["median_ms"])?,num(&r["paired_delta"]["median_ms"])?,opt("reference_delta_ms",false),opt("median_change_ms",true),num(&r["limit_ms"])?).unwrap()
    }
    s += END;
    s.push_str("<p>Direct and route show medians. The gap is the median of route minus direct within each pair. Change compares that gap with the reference window.</p>");
    let rows = v["samples"].as_array().ok_or("Missing latency samples")?;
    if rows.len() as u64 != runs || !(5..=100).contains(&runs) {
        return Err("Invalid latency sample count");
    }
    s.push_str("<details><summary>Inspect individual timings</summary><p>Direct / route in milliseconds, in collection order.</p>");
    let mut headers = vec!["Pair"];
    for stage in stages {
        headers.push(stage["stage"].as_str().ok_or("Missing stage")?)
    }
    s += &table(&headers);
    for row in rows {
        write!(s, "<tr><td>{}</td>", n(&row["pair"])?).unwrap();
        for i in 0..stages.len() {
            write!(
                s,
                "<td>{:.2} / {:.2}</td>",
                num(&row["direct"][i])?,
                num(&row["route"][i])?
            )
            .unwrap();
        }
        s.push_str("</tr>")
    }
    Ok(s + END + "</details>")
}
fn challenge(rows: &[V]) -> R<String> {
    let mut s = String::from("<h3>WWW-Authenticate · controlled header tests</h3>");
    s += &table(&[
        "Command",
        "Header omitted",
        "Direct",
        "Route",
        "CLI outcome",
        "Exit",
    ]);
    for row in rows {
        let omit = match row.get("omit") {
            Some(V::Null) => "Neither",
            Some(k) if k == 1 => "Route",
            Some(k) if k == 0 => "Direct",
            _ => return Err("Invalid challenge case"),
        };
        let r = &row["report"];
        verdict(r)?;
        let side = |k: &str| match r["evidence"][k]["www_authenticate"].as_bool() {
            Some(true) => "Present",
            Some(false) => "Absent",
            _ => "Unknown",
        };
        write!(
            s,
            "<tr><td>{}</td><td>{omit}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            txt(&row["command"]),
            side("direct"),
            side("route"),
            txt(r["findings"][0]
                .as_str()
                .map(|_| &r["findings"][0])
                .unwrap_or(&r["verdict"])),
            n(&row["exit"])?
        )
        .unwrap();
    }
    Ok(s+END+"<p>When both headers are present, matching 401 responses still leave the authenticated RPC result inconclusive.</p>"+&advice("If header loss occurs on a live route, inspect challenge forwarding at each hop and verify well-known metadata discovery."))
}
fn generic(v: &V) -> String {
    let mut s = String::new();
    if v["scope"] == "catalog inventory" {
        write!(
            s,
            "<p>Protocol {} · {} page(s) · {} excluded</p><div class='chips'>",
            txt(&v["protocol"]),
            n(&v["pages"]).unwrap_or(0),
            n(&v["excluded"]).unwrap_or(0)
        )
        .unwrap();
        for t in v["tools"].as_array().into_iter().flatten() {
            write!(s, "<code>{}</code> ", txt(t)).unwrap()
        }
        return s + "</div>";
    }
    if let Some(points) = v["checkpoints"].as_array() {
        s += &table(&["Checkpoint", "Source", "Status", "Observation"]);
        for p in points {
            write!(
                s,
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                txt(&p["name"]),
                txt(&p["source"]),
                txt(&p["status"]),
                txt(&p["summary"])
            )
            .unwrap();
        }
        s += END;
        if v["scope"] == "access" {
            s += &table(&[
                "Comparison",
                "From",
                "To",
                "Added",
                "Removed",
                "Scope changed",
            ]);
            for d in v["differences"].as_array().into_iter().flatten() {
                let list = |key: &str| {
                    d[key]
                        .as_array()
                        .map(|a| {
                            if a.is_empty() {
                                "None".to_string()
                            } else {
                                a.iter().map(txt).collect::<Vec<_>>().join(", ")
                            }
                        })
                        .unwrap_or_else(|| "—".to_string())
                };
                write!(
                    s,
                    "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                    txt(&d["axis"]),
                    txt(&d["from"]),
                    txt(&d["to"]),
                    list("added"),
                    list("removed"),
                    list("scope_changed")
                )
                .unwrap()
            }
            s += END;
            s+="<p>Names are compared only for complete catalogs on the same protocol or paired manifests. Profile labels are supplied by the operator. Discovery does not prove execution rights.</p>";
        }
        return s;
    }
    let e = &v["evidence"];
    let mut body = String::new();
    for (key, label) in [
        ("www_authenticate", "WWW-Authenticate"),
        ("bearer", "Bearer"),
        ("resource_metadata", "Resource metadata"),
        ("http", "HTTP status"),
        ("issuer_matches", "Issuer matches"),
        ("s256", "S256 advertised"),
        ("resource_matches", "Resource matches"),
        ("single_server", "Single server"),
        ("media", "Response type"),
        ("object", "JSON object"),
    ] {
        let val = |side: &str| match &e[side][key] {
            V::Bool(true) => "Yes".into(),
            V::Bool(false) => "No".into(),
            V::Number(x) => x.to_string(),
            V::String(x) if key == "media" => esc(x),
            _ => "—".into(),
        };
        if e["direct"].get(key).is_some() || e["route"].get(key).is_some() {
            write!(
                body,
                "<tr><td>{label}</td><td>{}</td><td>{}</td></tr>",
                val("direct"),
                val("route")
            )
            .unwrap()
        }
    }
    if !body.is_empty() {
        s += &table(&["Check", "Direct", "Route"]);
        s += &body;
        s += END
    }
    let timing = v.get("timing").unwrap_or(&e["timing"]);
    if timing.is_object() {
        s += &table(&["Path", "Progress arrivals (ms)", "Completion (ms)"]);
        for side in ["direct", "route"] {
            let t = &timing[side];
            let updates = t["updates_ms"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(V::as_f64)
                .map(|x| format!("{x:.2}"))
                .collect::<Vec<_>>()
                .join(", ");
            write!(
                s,
                "<tr><td>{side}</td><td>{updates}</td><td>{:.2}</td></tr>",
                t["completion_ms"].as_f64().unwrap_or_default()
            )
            .unwrap()
        }
        s += END;
    }
    for k in [
        "removed",
        "added",
        "changed",
        "first_late_update",
        "structured_equal",
        "http",
        "has_result",
        "media",
        "content_blocks",
    ] {
        if let Some(x) = e.get(k).filter(|x| !x.is_null() && !x.is_object()) {
            write!(
                s,
                "<p><strong>{}</strong>　{}</p>",
                k.replace('_', " "),
                esc(&x.to_string())
            )
            .unwrap()
        }
    }
    s
}

struct Document {
    title: String,
    sub: String,
    nav: String,
    body: String,
    count: usize,
}
impl Document {
    fn add(&mut self, v: &V, label: &str, note: &str, cases: Option<&[V]>) -> R<()> {
        self.count += 1;
        if self.count > 32 {
            return Err("Maximum 32 report sections");
        }
        let i = self.count;
        let base = &v["evidence"]["baseline"];
        let (name, status, summary) = if let Some(rows) = cases {
            (
                "OAuth challenges",
                badge("lab", "Controlled test"),
                format!("{} challenge cases", rows.len()),
            )
        } else if v["scope"] == "access" {
            let rows = v["checkpoints"].as_array().ok_or("Missing access rows")?;
            (
                "Access policy",
                verdict(v)?,
                format!(
                    "{} of {} profile checks passed",
                    rows.iter().filter(|r| r["status"] == "pass").count(),
                    rows.len()
                ),
            )
        } else if v["scope"] == "catalog inventory" {
            (
                "Tool inventory",
                badge("ok", "Discovered"),
                format!(
                    "{} tools · {} page(s)",
                    v["tools"].as_array().map_or(0, Vec::len),
                    n(&v["pages"])?
                ),
            )
        } else if v["verification_version"] == 1 {
            (
                "Fix verification",
                badge(
                    if v["verdict"] == "unchanged" {
                        "ok"
                    } else {
                        "bad"
                    },
                    &txt(&v["outcome"]),
                ),
                format!(
                    "{} resolved · {} persistent · {} new",
                    v["changes"]["resolved"].as_array().map_or(0, Vec::len),
                    v["changes"]["persistent"].as_array().map_or(0, Vec::len),
                    v["changes"]["introduced"].as_array().map_or(0, Vec::len)
                ),
            )
        } else if base.is_object() {
            let fail = base["failed_on"]
                .as_str()
                .ok_or("Invalid availability result")?;
            (
                "Tool availability",
                if fail == "neither" {
                    badge("ok", "Meets baseline")
                } else {
                    badge("bad", "Below baseline")
                },
                format!(
                    "{} direct · {} minimum",
                    n(&base["direct"]["observed"])?,
                    n(&base["minimum_tools"])?
                ),
            )
        } else if v["latency_version"] == 1 {
            (
                "Stage latency",
                if v["verdict"] == "unchanged" {
                    badge("ok", "No sustained change")
                } else {
                    verdict(v)?
                },
                format!(
                    "{} pairs · {} stages",
                    n(&v["runs"])?,
                    v["stages"].as_array().map_or(0, Vec::len)
                ),
            )
        } else {
            (
                "Diagnostic result",
                verdict(v)?,
                txt(v.get("stage").or(v.get("scope")).unwrap_or(&v["verdict"])),
            )
        };
        let title = if label.is_empty() {
            name.to_owned()
        } else {
            esc(label)
        };
        write!(self.nav,"<a href='#s{i}'><span class='index'>{i:02} / {title}<b>↘</b></span><strong>{summary}</strong>{status}</a>").unwrap();
        write!(self.body,"<section id='s{i}'><div class='head'><div class='row'><span class='num'>{i:02}</span><h2>{title}</h2></div>{status}</div>").unwrap();
        if !note.is_empty() {
            write!(self.body, "<p class='note'>{}</p>", esc(note)).unwrap()
        }
        if let Some(rows) = cases {
            self.body += &challenge(rows)?
        } else {
            verdict(v)?;
            for f in v["findings"].as_array().into_iter().flatten().take(
                if v["verification_version"] == 1 {
                    1
                } else {
                    usize::MAX
                },
            ) {
                write!(self.body, "<p><strong>{}</strong></p>", txt(f)).unwrap()
            }
            if let Some(reason) = v["reason"].as_str() {
                write!(self.body, "<p>{}</p>", esc(reason)).unwrap()
            }
            if base.is_object() {
                self.body += &availability(base)?;
            }
            if v["latency_version"] == 1 {
                self.body += &latency(v)?;
            }
            if v["scope"] == "performance" {
                for edge in v["boundaries"]
                    .as_array()
                    .ok_or("Missing performance boundaries")?
                {
                    write!(
                        self.body,
                        "<h3>{} · {}</h3><p>{}</p>",
                        txt(&edge["name"]),
                        txt(&edge["status"]),
                        txt(&edge["summary"])
                    )
                    .unwrap();
                    if let Some(counts) = edge["progress"]["late_counts"].as_array() {
                        let values = counts
                            .iter()
                            .map(|c| n(c).map(|i| i.to_string()))
                            .collect::<R<Vec<_>>>()?;
                        write!(
                            self.body,
                            "<p>Late pairs by update, in order · {} · threshold {:.1} ms</p>",
                            values.join(" / "),
                            num(&edge["progress"]["limit_ms"])?
                        )
                        .unwrap();
                    }
                    if let Some(t) = edge.get("latency") {
                        if edge["progress"]["late_counts"].is_array() {
                            self.body
                                .push_str("<details><summary>Inspect progress arrivals</summary>");
                            self.body +=
                                &table(&["Pair", "Direct updates (ms)", "Route updates (ms)"]);
                            for row in t["samples"].as_array().ok_or("Missing samples")? {
                                write!(self.body, "<tr><td>{}</td>", n(&row["pair"])?).unwrap();
                                for i in 0..2 {
                                    let values = row["updates_ms"][i]
                                        .as_array()
                                        .ok_or("Missing progress")?
                                        .iter()
                                        .map(|x| num(x).map(|ms| format!("{ms:.2}")))
                                        .collect::<R<Vec<_>>>()?;
                                    write!(self.body, "<td>{}</td>", values.join(", ")).unwrap();
                                }
                                self.body.push_str("</tr>");
                            }
                            self.body += END;
                            self.body.push_str("</details>");
                        }
                        self.body += &latency(t)?
                    }
                }
            } else {
                self.body += &generic(v);
            }
            if v["verification_version"] == 1 {
                self.body += &table(&["Observation", "Before", "After"]);
                if let Some(m) = v["measurements"]["before"].as_object() {
                    for (k, val) in m {
                        write!(
                            self.body,
                            "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
                            esc(k),
                            txt(val),
                            txt(&v["measurements"]["after"][k])
                        )
                        .unwrap();
                    }
                }
                self.body += END;
                if v["outcome"] != "clean" {
                    self.body += &table(&["Rule", "Before", "After"]);
                    for key in ["resolved", "persistent", "introduced"] {
                        for id in v["changes"][key].as_array().into_iter().flatten() {
                            let k = id.as_str().ok_or("Invalid verification rule")?;
                            let cell = |side: &str| {
                                v[side][k]["observation"]
                                    .as_str()
                                    .map(esc)
                                    .unwrap_or_else(|| "Passed".to_owned())
                            };
                            write!(
                                self.body,
                                "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
                                esc(k),
                                cell("before"),
                                cell("after")
                            )
                            .unwrap();
                        }
                    }
                    self.body += END;
                }
            }
            for d in v["diagnoses"].as_array().into_iter().flatten() {
                write!(self.body,"<h3>{}</h3><p>{}</p><p><strong>Possible explanation</strong> {}</p><p><strong>Alternative</strong> {}</p>{}",txt(&d["id"]),txt(&d["observation"]),txt(&d["hypothesis"]),txt(&d["alternative"]),advice(d["check"].as_str().unwrap_or(""))).unwrap();
            }
            if let Some(next) = v["next"].as_str() {
                self.body += &advice(next)
            }
        }
        self.body.push_str("</section>");
        Ok(())
    }
    fn html(&self) -> String {
        let title = esc(&self.title);
        let sub = esc(&self.sub);
        format!(
            r##"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"><title>{title} · MCPedge</title><style>{}</style></head><body id="top"><header><div class="wrap">
 <div class="brand"><div class="logo"><svg width="32" height="26" viewBox="0 0 32 26" aria-hidden="true"><path d="M2 19 10 5l6 10L22 5l8 14" fill="none" stroke="turquoise" stroke-linecap="round" stroke-linejoin="round" stroke-width="4"/></svg>MCP<b>edge</b></div><small>Offline report　/　v{}</small></div>
 <div class="hero"><svg class="motif" viewBox="0 0 320 125" aria-hidden="true"><g fill="none" stroke-width="2"><path stroke="slateblue" d="M5 80H65L103 42H211L250 81H320 M5 92H75L113 54H201L240 93H320 M5 104H85L123 66H191L230 105H320"/><path stroke="turquoise" d="M5 30H65L101 66H191L235 22H320"/></g><g fill="turquoise"><circle cx="65" cy="30" r="5"/><circle cx="191" cy="66" r="6"/><circle cx="235" cy="22" r="5"/></g></svg>
 <div class="eyebrow">MCP diagnostics</div><h1>{title}</h1><p>{sub}</p></div></div></header><main><nav aria-label="Results">{}</nav>{}<div class="foot"><span>MCPedge · Local analysis · No network required</span><a href="#top">Back to top ↑</a></div></main></body></html>"##,
            include_str!("report.css"),
            env!("CARGO_PKG_VERSION"),
            self.nav,
            self.body
        )
    }
}
pub fn run(args: &[String]) -> R<()> {
    let mut doc = Document {
        title: "Diagnostic report".into(),
        sub: String::new(),
        nav: String::new(),
        body: String::new(),
        count: 0,
    };
    let mut args = args.iter();
    let (mut label, mut note, mut output) = ("", "", None);
    let mut total = 0;
    while let Some(k) = args.next() {
        if k.starts_with("--") {
            let val = args
                .next()
                .filter(|v| !v.starts_with("--"))
                .ok_or("Missing report option value")?;
            match k.as_str() {
                "--title" => doc.title = val.clone(),
                "--subtitle" => doc.sub = val.clone(),
                "--output" if output.is_none() => output = Some(val),
                "--label" => label = val,
                "--note" => note = val,
                _ => return Err("Unknown or duplicate report option"),
            }
        } else {
            let data = file(k)?;
            total += data.len();
            if total > 16777216 {
                return Err("Report inputs exceed 16 MiB");
            }
            let rows = match serde_json::from_str::<V>(&data) {
                Ok(v) => vec![v],
                Err(_) => data
                    .lines()
                    .filter(|l| !l.trim().is_empty())
                    .take(33)
                    .map(|l| serde_json::from_str(l).map_err(|_| "Invalid diagnostic JSON"))
                    .collect::<R<Vec<V>>>()?,
            };
            if rows.is_empty() || rows.len() > 32 {
                return Err("Expected 1 to 32 records per input");
            }
            if rows
                .iter()
                .all(|r| r.get("report").is_some() && r.get("omit").is_some())
            {
                doc.add(&V::Null, label, note, Some(&rows))?
            } else {
                for v in rows {
                    doc.add(&v, label, note, None)?
                }
            }
            label = "";
            note = "";
        }
    }
    if doc.count == 0 || !label.is_empty() || !note.is_empty() {
        return Err("Supply diagnostic JSON after each label or note");
    }
    let html = doc.html();
    if let Some(path) = output {
        let mut f = std::fs::File::create_new(path)
            .map_err(|_| "Cannot create report. Choose a new writable filename.")?;
        f.write_all(html.as_bytes())
            .map_err(|_| "Cannot write report")?;
    } else {
        std::io::stdout()
            .write_all(html.as_bytes())
            .map_err(|_| "Cannot write HTML")?
    }
    Ok(())
}
