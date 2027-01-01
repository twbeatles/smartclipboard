//! Import value normalization (Single Responsibility: coerce stored values).
//!
//! Mirrors the Python bool normalization (1/true/yes/on/예/y) and keeps
//! timestamp storage in the app-native lexical format.

pub(crate) fn current_timestamp_str() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

pub(crate) fn normalize_import_timestamp(raw: Option<&str>) -> String {
    const APP_FORMAT: &str = "%Y-%m-%d %H:%M:%S";
    let t = raw.unwrap_or("").trim();
    // App-native timestamps pass through untouched.
    if chrono::NaiveDateTime::parse_from_str(t, APP_FORMAT).is_ok() {
        return t.to_string();
    }
    // Offset-aware ISO input keeps its instant, shown as local wall-clock.
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(t) {
        return dt
            .with_timezone(&chrono::Local)
            .format(APP_FORMAT)
            .to_string();
    }
    // Date-only input starts at midnight.
    if let Ok(d) = chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d") {
        return d
            .and_hms_opt(0, 0, 0)
            .map(|dt| dt.format(APP_FORMAT).to_string())
            .unwrap_or_else(current_timestamp_str);
    }
    // Anything else would corrupt lexical timestamp ordering: stamp the
    // import time instead of storing garbage.
    current_timestamp_str()
}

/// Mirrors Python's CSV/JSON bool normalization (1/true/yes/on/예/y).
pub(crate) fn import_bool(value: Option<&serde_json::Value>) -> Option<i64> {
    match value? {
        serde_json::Value::Bool(b) => Some(i64::from(*b)),
        serde_json::Value::Number(n) => n.as_i64().filter(|x| *x == 0 || *x == 1),
        serde_json::Value::String(s) => match s.trim().to_lowercase().as_str() {
            "1" | "true" | "yes" | "on" | "예" | "y" => Some(1),
            "0" | "false" | "no" | "off" | "아니오" | "n" => Some(0),
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn import_nonnegative(value: Option<&serde_json::Value>) -> Option<i64> {
    match value? {
        serde_json::Value::Bool(_) => None,
        serde_json::Value::Number(n) => n.as_i64().map(|x| x.max(0)),
        serde_json::Value::String(s) => s.trim().parse::<i64>().ok().map(|x| x.max(0)),
        _ => None,
    }
}

/// Mirrors Python's normalize_collection_lookup_key: ints and numeric strings.
pub(crate) fn collection_key(value: Option<&serde_json::Value>) -> Option<i64> {
    match value? {
        serde_json::Value::Bool(_) | serde_json::Value::Null => None,
        serde_json::Value::Number(n) => n.as_i64(),
        serde_json::Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}
