// Stateless HTTP request metadata and schema-declared parameter mirrors.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
pub const MODERN: &str = "2026-07-28";

pub fn params(p: &V) -> V {
    let mut out = p.clone();
    let m = &mut out["_meta"];
    m["io.modelcontextprotocol/protocolVersion"] = json!(MODERN);
    m["io.modelcontextprotocol/clientInfo"] =
        json!({"name":"mcpedge","version":env!("CARGO_PKG_VERSION")});
    m["io.modelcontextprotocol/clientCapabilities"] = json!({});
    out
}
pub fn encoded(s: &str) -> String {
    if s.trim() != s
        || !s.bytes().all(|c| (32..127).contains(&c))
        || s.starts_with("=?base64?") && s.ends_with("?=")
    {
        format!("=?base64?{}?=", STANDARD.encode(s))
    } else {
        s.to_owned()
    }
}
pub type Mirrors = BTreeMap<String, (Vec<String>, String)>;
pub fn mirrors(schema: &V) -> R<Mirrors> {
    fn walk(v: &V, path: &mut Vec<String>, reachable: bool, m: &mut Mirrors) -> R<()> {
        if let Some(header) = v.get("x-mcp-header") {
            let key = header
                .as_str()
                .ok_or("Invalid header annotation")?
                .to_ascii_lowercase();
            let typ = v["type"].as_str().unwrap_or("");
            if !reachable
                || path.is_empty()
                || key.is_empty()
                || !key
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c))
                || !matches!(typ, "string" | "boolean" | "integer")
                || m.insert(key, (path.clone(), typ.into())).is_some()
            {
                return Err("Invalid header annotation");
            }
        }
        if let Some(obj) = v.as_object() {
            for (k, x) in obj {
                if k == "properties" {
                    if let Some(fields) = x.as_object() {
                        for (name, sub) in fields {
                            path.push(name.clone());
                            walk(sub, path, reachable, m)?;
                            path.pop();
                        }
                    }
                } else if x.is_array() || x.is_object() {
                    walk(x, path, false, m)?
                }
            }
        } else if let Some(arr) = v.as_array() {
            for x in arr {
                walk(x, path, false, m)?
            }
        }
        Ok(())
    }
    let mut m = Mirrors::new();
    walk(schema, &mut vec![], true, &mut m)?;
    Ok(m)
}
pub fn headers(mut req: ureq::Request, p: &V, m: &Mirrors) -> R<ureq::Request> {
    req = req.set(
        "Mcp-Name",
        &encoded(p["name"].as_str().ok_or("Missing tool name")?),
    );
    for (name, (path, typ)) in m {
        let mut x = &p["arguments"];
        for k in path {
            x = &x[k];
        }
        let val = match (x, typ.as_str()) {
            (V::Null, _) => continue,
            (V::String(s), "string") => encoded(s),
            (V::Bool(b), "boolean") => b.to_string(),
            (V::Number(n), "integer")
                if n.as_i64()
                    .is_some_and(|i| i.unsigned_abs() <= 9007199254740991) =>
            {
                n.to_string()
            }
            _ => return Err("Invalid mirrored argument"),
        };
        req = req.set(&format!("Mcp-Param-{name}"), &val);
    }
    Ok(req)
}
