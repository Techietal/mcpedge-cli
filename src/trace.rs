use super::*;
fn parse(s: &str) -> R<Vec<V>> {
    let rows = s
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str::<V>(l).map_err(|_| "Invalid JSONL"))
        .collect::<R<Vec<_>>>()?;
    if rows.is_empty()
        || rows.iter().any(|r| {
            !r["session_id"].is_string()
                || r["session_id"] != rows[0]["session_id"]
                || r["transport"] != "http"
        })
    {
        return Err("Expected one HTTP capture per file");
    }
    Ok(rows)
}
fn ts(r: &V) -> R<i64> {
    use toml::value::{Datetime, Offset};
    let raw = r["ts"].as_str().ok_or("Missing timestamp")?;
    // TOML permits omitted seconds and local dates. Traces need a full
    // RFC 3339 instant, including seconds and an explicit UTC offset.
    let invalid = "Invalid timestamp";
    if raw.as_bytes().get(16) != Some(&b':') {
        return Err(invalid);
    }
    let parsed = raw.parse::<Datetime>().map_err(|_| invalid)?;
    let date = parsed.date.ok_or(invalid)?;
    let time = parsed.time.ok_or(invalid)?;
    let offset = match parsed.offset.ok_or(invalid)? {
        Offset::Z => 0,
        Offset::Custom { minutes } => i64::from(minutes),
    };
    // Count completed Gregorian years and days relative to 1970-01-01.
    // Euclidean division also covers year 0000.
    let before = |year: i64| {
        let y = year - 1;
        y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400)
    };
    let year = i64::from(date.year);
    let start =
        [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334][usize::from(date.month) - 1];
    let leap = date.month > 2 && before(year + 1) - before(year) == 366;
    let days = before(year) - before(1970) + start + i64::from(leap) + i64::from(date.day) - 1;
    let minutes = days * 1440 + i64::from(time.hour) * 60 + i64::from(time.minute) - offset;
    Ok((minutes * 60 + i64::from(time.second)) * 1_000_000 + i64::from(time.nanosecond / 1000))
}

#[test]
fn timestamp_offsets_and_precision() {
    let micros = |s| ts(&json!({"ts":s})).unwrap();
    assert_eq!(micros("1970-01-01T05:30:00+05:30"), 0);
    assert_eq!(micros("1969-12-31T23:59:59.999999999Z"), -1);
    assert_eq!(micros("1969-12-31T16:00:00.123456789-08:00"), 123456);
    assert_eq!(micros("2000-03-01T00:00:00Z"), 951868800000000);
    assert_eq!(micros("2000-02-29T23:59:60Z"), 951868800000000);
    assert_eq!(
        micros("2100-03-01T00:00:00Z") - micros("2100-02-28T00:00:00Z"),
        86400000000
    );
}

#[test]
fn reject_incomplete_timestamps() {
    for s in [
        "2026-01-01",
        "2026-01-01T00:00Z",
        "2026-01-01T00:00:00",
        "1900-02-29T00:00:00Z",
        "2026-01-01T00:00:00+24:00",
        "bad",
    ] {
        assert!(ts(&json!({"ts":s})).is_err(), "{s}");
    }
}
fn step(rs: &[V], m: &str) -> R<Step> {
    let mut calls = rs
        .iter()
        .filter(|r| r["direction"] == "c2s" && r["raw"]["method"] == m);
    let req = calls
        .next()
        .ok_or("Missing request. Expected initialize, tools/list and tools/call")?;
    if calls.next().is_some() || req["exchange"].is_null() || req["raw"]["id"].is_null() {
        return Err("Expected one identifiable exchange per method");
    }
    let start = ts(req)?;
    let mut s = Step {
        params: req["raw"]["params"].clone(),
        ..Default::default()
    };
    let token = s.params["_meta"]["progressToken"].clone();
    if let Some(meta) = s.params["_meta"].as_object_mut() {
        meta.remove("progressToken");
        if meta.is_empty() {
            s.params.as_object_mut().unwrap().remove("_meta");
        }
    }
    let mut done = false;
    for r in rs
        .iter()
        .filter(|r| r["direction"] == "s2c" && r["exchange"] == req["exchange"])
    {
        let elapsed = (ts(r)? - start) as f64 / 1000.;
        if elapsed < 0. || done {
            return Err("Invalid trace order or extra response");
        }
        let packet = &r["raw"];
        if packet["method"].is_string() {
            if packet["method"] == "notifications/progress"
                && !token.is_null()
                && packet["params"]["progressToken"] == token
            {
                s.progress
                    .push((packet["params"]["progress"].clone(), elapsed))
            }
            continue;
        }
        s.status = r["status"].as_u64().ok_or("Missing HTTP status")? as u16;
        s.auth = oauth::captured(&r["transport_headers"]);
        s.mime = live::media(
            r["transport_headers"]["content_type"]
                .as_str()
                .unwrap_or(""),
        );
        if packet.get("result").is_some() {
            if packet["id"] != req["raw"]["id"] {
                return Err("Response ID mismatch");
            }
            s.result = Some(packet["result"].clone());
        }
        s.ms = elapsed;
        done = true;
    }
    if !done {
        return Err("Truncated exchange or missing response");
    }
    Ok(s)
}
pub fn run(left: &str, right: &str, o: &Opt) -> R<V> {
    let (l, r) = (parse(left)?, parse(right)?);
    for (i, m) in METHODS.iter().enumerate() {
        let (a, b) = (step(&l, m)?, step(&r, m)?);
        if let Some(v) = diff(i, &a, &b, o)? {
            return Ok(v);
        }
        if i == 2 {
            return Ok(same(&a, &b, true));
        }
    }
    unreachable!()
}
