// An operator-supplied minimum contract. Additional tools are allowed.
use super::*;
use std::collections::BTreeSet;

#[derive(serde::Serialize)]
pub struct Baseline {
    minimum: u64,
    required: BTreeSet<String>,
}

pub fn valid_name(s: &str) -> bool {
    !s.is_empty() && !s.chars().any(|c| c.is_control() || c.is_whitespace())
}

pub fn list(path: &str) -> R<V> {
    let doc: V = serde_json::from_str(&file(path)?).map_err(|_| "Invalid tool list JSON")?;
    parse(doc)
}
pub fn parse(doc: V) -> R<V> {
    if let Some(pages) = doc.get("pages") {
        let pages = pages
            .as_array()
            .filter(|x| (1..=100).contains(&x.len()))
            .ok_or("Expected 1–100 catalog pages")?;
        let mut expected = &V::Null;
        let mut seen = BTreeSet::new();
        let mut tools = vec![];
        for (i, page) in pages.iter().enumerate() {
            if page["cursor"] != *expected || i > 0 && expected.is_null() {
                return Err("Broken catalog cursor chain");
            }
            let r = &page["result"];
            if page.get("error").is_some() || r.get("error").is_some() {
                return Err("Catalog page contains an error");
            }
            tools.extend_from_slice(r["tools"].as_array().ok_or("Missing page tools")?);
            expected = &r["nextCursor"];
            if !expected.is_null()
                && (!expected.is_string() || !seen.insert(expected.as_str().unwrap()))
            {
                return Err("Invalid or repeated catalog cursor");
            }
        }
        if !expected.is_null() {
            return Err("Truncated paginated catalog");
        }
        let result = json!({"tools":tools});
        catalog(&result)?;
        return Ok(result);
    }
    let result = if doc.get("jsonrpc").is_some() {
        if doc["jsonrpc"] != "2.0" || doc.get("error").is_some() || doc["id"].is_null() {
            return Err("Expected a successful JSON-RPC response");
        }
        doc["result"].clone()
    } else {
        doc
    };
    catalog(&result)?;
    Ok(result)
}

pub fn snapshot(result: &V) -> R<V> {
    let names = catalog(result)?.into_keys().collect::<Vec<_>>();
    if names.is_empty() {
        return Err("Cannot snapshot an empty catalog");
    }
    Ok(json!({"version":1,"minimum_tools":names.len(),"required_tools":names}))
}

impl Baseline {
    pub fn load(path: &str) -> R<Self> {
        let v: V = serde_json::from_str(&file(path)?).map_err(|_| "Invalid baseline JSON")?;
        if v["version"].as_u64() != Some(1)
            || v.as_object()
                .ok_or("Expected baseline object")?
                .keys()
                .any(|k| !matches!(k.as_str(), "version" | "minimum_tools" | "required_tools"))
        {
            return Err("Expected baseline version 1 with minimum_tools and required_tools");
        }
        let minimum = v["minimum_tools"]
            .as_u64()
            .ok_or("Expected nonnegative minimum_tools")?;
        let mut required = BTreeSet::new();
        for name in v["required_tools"]
            .as_array()
            .ok_or("Expected required_tools array")?
        {
            let s = name
                .as_str()
                .filter(|n| valid_name(n))
                .ok_or("Invalid required tool name")?;
            if !required.insert(s.to_owned()) {
                return Err("Duplicate required tool name");
            }
        }
        if minimum == 0 && required.is_empty() {
            return Err("Empty baseline");
        }
        Ok(Self { minimum, required })
    }
    fn assess(&self, map: &BTreeMap<&str, &V>) -> V {
        let missing: Vec<_> = self
            .required
            .iter()
            .filter(|n| !map.contains_key(n.as_str()))
            .collect();
        let shortfall = self.minimum.saturating_sub(map.len() as u64);
        json!({"observed":map.len(),"count_shortfall":shortfall,"missing_required":missing,"passed":shortfall==0&&missing.is_empty()})
    }
    pub fn evaluate(&self, direct: &BTreeMap<&str, &V>, route: Option<&BTreeMap<&str, &V>>) -> V {
        let d = self.assess(direct);
        let mut out =
            json!({"minimum_tools":self.minimum,"required_count":self.required.len(),"direct":d});
        let left = d["passed"] == false;
        let right = if let Some(r) = route {
            out["route"] = self.assess(r);
            out["route_only_names"] = json!(r.keys().filter(|n| !direct.contains_key(**n)).count());
            out["direct_only_names"] =
                json!(direct.keys().filter(|n| !r.contains_key(**n)).count());
            out["route"]["passed"] == false
        } else {
            false
        };
        out["failed_on"] = json!(match (left, right) {
            (true, true) => "both",
            (true, false) => "direct",
            (false, true) => "route",
            _ => "neither",
        });
        out
    }
    pub fn check(&self, a: &V, b: Option<&V>) -> R<V> {
        let report = self.evaluate(&catalog(a)?, b.map(catalog).transpose()?.as_ref());
        let failed = report["failed_on"] != "neither";
        let mut out = json!({"stage":"tools/list","scope":"availability only","verdict":if failed{"changed"}else{"unchanged"},"evidence":{"baseline":report}});
        if failed {
            out["findings"] = json!(["tool availability below baseline"]);
            out["next"] = json!(advice(&report));
        }
        Ok(out)
    }
}
pub fn advice(report: &V) -> &'static str {
    match report["failed_on"].as_str(){
        Some("both")=>"Both paths fail the baseline. Verify shared deployment, enabled extensions and identity before blaming a gateway.",
        Some("route")=>"Only the routed catalog fails. Compare route filters and effective permissions.",
        _=>"Verify the direct deployment, extension registration and identity against the intended baseline."
    }
}
