use crate::client::{send_authed, ApiError, Outcome, Paths};
use serde_json::{json, Map, Value};

type Fields = Map<String, Value>;

fn kv_path(kind: &str, path: &str) -> String {
    format!("kv/{kind}/{}", path.trim_matches('/'))
}

fn fetch(paths: &Paths, path: &str) -> Result<Option<Fields>, ApiError> {
    match send_authed(paths, "GET", &kv_path("data", path), None) {
        Ok(answer) => Ok(Some(answer.pointer("/data/data").and_then(Value::as_object).cloned().unwrap_or_default())),
        Err(ApiError::NotFound) => Ok(None),
        Err(other) => Err(other),
    }
}

fn print_value(value: &Value) {
    match value {
        Value::String(s) => println!("{s}"),
        other => println!("{other}"),
    }
}

fn stdin_value() -> Outcome<String> {
    std::io::read_to_string(std::io::stdin())
        .map(|s| s.trim_end_matches(['\n', '\r']).to_string())
        .map_err(|e| format!("cannot read the value from stdin: {e}"))
}

pub fn get(paths: &Paths, path: &str, field: Option<&str>) -> Outcome<()> {
    let fields = fetch(paths, path).map_err(String::from)?.ok_or_else(|| format!("no secret at {path}"))?;
    match field {
        Some(name) => fields.get(name).map(print_value).ok_or_else(|| format!("{path} has no field {name}")),
        None => serde_json::to_string_pretty(&fields).map(|s| println!("{s}")).map_err(|e| e.to_string()),
    }
}

pub enum PutMode {
    KeepOtherFields,
    ReplaceSecret,
}

fn fields_to_keep(paths: &Paths, path: &str, field: &str) -> Outcome<Fields> {
    let existing = fetch(paths, path).map_err(|error| match error {
        ApiError::Forbidden(_) => format!(
            "this machine may not read {path}, so its other fields cannot be kept (OpenBao answered 403); \
             put --replace writes only {field} without reading, and drops any other fields"
        ),
        other => other.into(),
    })?;
    Ok(existing.unwrap_or_default().into_iter().filter(|(name, _)| name != field).collect())
}

pub fn put(paths: &Paths, path: &str, field: &str, mode: PutMode) -> Outcome<()> {
    let value = stdin_value()?;
    let kept = match mode {
        PutMode::KeepOtherFields => fields_to_keep(paths, path, field)?,
        PutMode::ReplaceSecret => Fields::new(),
    };
    let secret = kept.into_iter().chain([(field.to_string(), Value::String(value))]).collect::<Fields>();
    send_authed(paths, "POST", &kv_path("data", path), Some(json!({ "data": secret })))?;
    eprintln!("saved {field} in {path}");
    Ok(())
}

pub fn list(paths: &Paths, path: &str) -> Outcome<()> {
    send_authed(paths, "LIST", &kv_path("metadata", path), None)?
        .pointer("/data/keys")
        .and_then(Value::as_array)
        .map(|keys| keys.iter().filter_map(Value::as_str).for_each(|k| println!("{k}")))
        .ok_or_else(|| format!("nothing under {path}"))
}
