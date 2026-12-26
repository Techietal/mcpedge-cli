// Paired observations in milliseconds, in protocol order. No payloads or endpoints.
use super::*;
pub const STAGES: [&str; 4] = [
    "initialize",
    "notifications/initialized",
    "tools/list",
    "tools/call",
];
const LIMITS: [&str; 4] = ["--init-ms", "--notify-ms", "--list-ms", "--call-ms"];

pub const MODERN_STAGES: [&str; 3] = ["server/discover", "tools/list", "tools/call"];
#[derive(Default)]
pub struct Pair {
    pub modern: bool,
    pub direct: Vec<f64>,
    pub route: Vec<f64>,
}
impl Pair {
    pub fn record(&mut self, a: &Step, b: &Step) {
        self.direct.push(a.ms);
        self.route.push(b.ms);
    }
    pub(super) fn delta(&self, i: usize) -> f64 {
        round(self.route[i] - self.direct[i])
    }
}
fn round(x: f64) -> f64 {
    (x * 1000.).round() / 1000.
}
fn sorted(mut a: Vec<f64>) -> Vec<f64> {
    a.sort_by(f64::total_cmp);
    a
}
fn median(a: &[f64]) -> f64 {
    round((a[(a.len() - 1) / 2] + a[a.len() / 2]) / 2.)
}
pub(super) fn stats(values: Vec<f64>) -> V {
    let a = sorted(values);
    let m = median(&a);
    let deviations = sorted(a.iter().map(|x| (x - m).abs()).collect());
    json!({"median_ms":m,"p95_ms":a[(95*a.len()).div_ceil(100)-1],"max_ms":a.last(),"mad_ms":median(&deviations)})
}
fn read(path: &str) -> R<Vec<Pair>> {
    parse(&rows(path)?)
}
pub(super) fn rows(path: &str) -> R<Vec<V>> {
    let input = file(path)?;
    let rows = if let Ok(v) = serde_json::from_str::<V>(&input) {
        if v["latency_version"] != 1 {
            return Err("Expected a latency report or paired JSONL");
        }
        v["samples"].as_array().ok_or("Missing samples")?.clone()
    } else {
        input
            .lines()
            .filter(|l| !l.trim().is_empty())
            .take(101)
            .map(|line| serde_json::from_str(line).map_err(|_| "Invalid paired JSONL"))
            .collect::<R<Vec<_>>>()?
    };
    if !(5..=100).contains(&rows.len()) {
        return Err("Expected 5 to 100 complete pairs");
    }
    Ok(rows)
}
pub(super) fn parse(rows: &[V]) -> R<Vec<Pair>> {
    let mut result = vec![];
    let mut width = None;
    for (i, row) in rows.iter().enumerate() {
        if row["matched"] != true || row["pair"].as_u64() != Some(i as u64 + 1) {
            return Err("Unmatched, incomplete or out-of-order pair");
        }
        let values = |key: &str| -> R<Vec<f64>> {
            row[key]
                .as_array()
                .ok_or("Missing times")?
                .iter()
                .map(|x| {
                    x.as_f64()
                        .filter(|v| (0.0..=86_400_000.).contains(v))
                        .map(round)
                        .ok_or("Invalid time in milliseconds")
                })
                .collect()
        };
        let p = Pair {
            modern: match row.get("modern") {
                None => false,
                Some(v) => v.as_bool().ok_or("Invalid protocol marker")?,
            },
            direct: values("direct")?,
            route: values("route")?,
        };
        let n = p.direct.len();
        if !(if p.modern { 2..=3 } else { 3..=4 }).contains(&n)
            || p.route.len() != n
            || *width.get_or_insert((n, p.modern)) != (n, p.modern)
        {
            return Err("Inconsistent stage counts");
        }
        result.push(p)
    }
    Ok(result)
}

pub struct Policy {
    limits: [f64; 4],
    call_limit: bool,
    notify_limit: bool,
    reference: Vec<Pair>,
}
impl Policy {
    pub fn parse(flags: &mut BTreeMap<String, String>, default: f64) -> R<Self> {
        let notify_limit = flags.contains_key("--notify-ms");
        let call_limit = flags.contains_key("--call-ms");
        let mut limits = [default; 4];
        for (i, key) in LIMITS.iter().enumerate() {
            if let Some(s) = flags.remove(*key) {
                limits[i] = s.parse::<u32>().map_err(|_| "Invalid stage threshold")? as f64;
            }
        }
        let reference = flags
            .remove("--latency-baseline")
            .map(|s| read(&s))
            .transpose()?
            .unwrap_or_default();
        Ok(Self {
            limits,
            reference,
            call_limit,
            notify_limit,
        })
    }
    pub fn validate(&self, width: usize, modern: bool) -> R<()> {
        if modern && self.notify_limit {
            return Err("No initialized notification in modern MCP");
        }
        if self.reference.first().is_some_and(|p| p.modern != modern) {
            return Err("Latency protocol mismatch");
        }
        if width != (if modern { 3 } else { 4 }) && self.call_limit {
            return Err("--call-ms requires tools/call samples");
        }
        if self
            .reference
            .first()
            .is_some_and(|p| p.direct.len() != width)
        {
            return Err("Latency baseline covers different stages");
        }
        Ok(())
    }
    pub fn report(&self, pairs: &[Pair]) -> R<V> {
        let n = pairs.len();
        let width = pairs[0].direct.len();
        let modern = pairs[0].modern;
        self.validate(width, modern)?;
        let mut stages = vec![];
        let mut findings = vec![];
        let names: &[&str] = if modern { &MODERN_STAGES } else { &STAGES };
        for (i, name) in names.iter().take(width).enumerate() {
            let limit_idx = if modern && i > 0 { i + 1 } else { i };
            let deltas = |rows: &[Pair]| rows.iter().map(|p| p.delta(i)).collect::<Vec<_>>();
            let reference = if self.reference.is_empty() {
                None
            } else {
                Some(median(&sorted(deltas(&self.reference))))
            };
            let limit = round(reference.unwrap_or(0.) + self.limits[limit_idx]);
            let gaps = deltas(pairs);
            let over = gaps.iter().filter(|d| **d > limit).count();
            let sustained = over * 5 >= 4 * n;
            if sustained {
                findings.push(format!(
                    "{name} exceeded the paired latency limit in {over}/{n} runs"
                ))
            }
            let gap_stats = stats(gaps);
            let change = reference.map(|r| round(gap_stats["median_ms"].as_f64().unwrap() - r));
            stages.push(json!({"stage":name,"direct":stats(pairs.iter().map(|p|p.direct[i]).collect()),"route":stats(pairs.iter().map(|p|p.route[i]).collect()),"paired_delta":gap_stats,"median_change_ms":change,"reference_delta_ms":reference,"tolerance_ms":self.limits[limit_idx],"limit_ms":limit,"over_limit":over,"sustained":sustained}));
        }
        let samples = pairs
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let mut row = json!({"pair":i+1,"matched":true,"direct":p.direct,"route":p.route});
                if modern {
                    row["modern"] = json!(true)
                }
                row
            })
            .collect::<Vec<_>>();
        let next = if self.reference.is_empty() {
            "A route gap includes network costs. Compare against an independent known-good run before attributing a regression."
        } else {
            "Check workload and network comparability before attributing changes to a service."
        };
        Ok(
            json!({"latency_version":1,"minimum_exceedance_percent":80,"scope":"paired stage latency","verdict":if findings.is_empty(){"unchanged"}else{"changed"},"runs":n,"reference_runs":self.reference.len(),"findings":findings,"stages":stages,"samples":samples,"next":next}),
        )
    }
}
pub fn offline(path: &str, mut flags: BTreeMap<String, String>, slow: f64) -> R<V> {
    let policy = Policy::parse(&mut flags, slow)?;
    if !flags.is_empty() {
        return Err("Unknown latency option");
    }
    policy.report(&read(path)?)
}
pub fn show(v: &V) {
    if let Some(rows) = v["stages"].as_array() {
        println!(
            "  {} pairs, milliseconds. P95 uses nearest rank.",
            v["runs"]
        );
        println!(
            "  {:27} {:>9} {:>9} {:>10} {:>9} {:>9} {:>9} {:>7}",
            "Stage", "Direct", "Route", "Route p95", "Gap", "Gap p95", "Limit", "Over"
        );
        for r in rows {
            let f = |x: &V| x.as_f64().unwrap();
            println!(
                "  {:27} {:9.2} {:9.2} {:10.2} {:9.2} {:9.2} {:9.2} {:>7}",
                r["stage"].as_str().unwrap(),
                f(&r["direct"]["median_ms"]),
                f(&r["route"]["median_ms"]),
                f(&r["route"]["p95_ms"]),
                f(&r["paired_delta"]["median_ms"]),
                f(&r["paired_delta"]["p95_ms"]),
                f(&r["limit_ms"]),
                r["over_limit"].as_u64().unwrap()
            );
        }
        for r in rows {
            if let Some(diff) = r["median_change_ms"].as_f64() {
                println!(
                    "  {}  median gap change {:+.2} ms",
                    r["stage"].as_str().unwrap(),
                    diff
                );
            }
        }
        println!(
            "  Direct, Route and Gap show medians. Gap is route minus direct within each pair."
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nearest_rank_and_mad() {
        let s = stats((1..=20).rev().map(|x| x as f64).collect());
        assert_eq!(
            s,
            json!({"median_ms":10.5,"p95_ms":19.0,"mad_ms":5.0,"max_ms":20.0})
        );
    }
    #[test]
    fn paired_gaps_are_signed() {
        let mut p = Pair::default();
        p.direct.push(100.2);
        p.route.push(100.1);
        assert_eq!(p.delta(0), -0.1);
        assert_eq!(stats(vec![-3., -5., -4.])["median_ms"], -4.);
    }
}
