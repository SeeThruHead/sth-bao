use crate::client::{send_authed, ApiError, Outcome, Paths};
use serde_json::{json, Map, Value};
use std::io::Read;

type Fields = Map<String, Value>;

fn kv_path(kind: &str, path: &str) -> String {
    format!("kv/{kind}/{}", path.trim_matches('/'))
}

fn fetch(paths: &Paths, path: &str) -> Outcome<Option<Fields>> {
    match send_authed(paths, "GET", &kv_path("data", path), None) {
        Ok(answer) => Ok(Some(answer.pointer("/data/data").and_then(Value::as_object).cloned().unwrap_or_default())),
        Err(ApiError::NotFound) => Ok(None),
        Err(other) => Err(other.into()),
    }
}

fn print_value(value: &Value) {
    match value {
        Value::String(s) => println!("{s}"),
        other => println!("{other}"),
    }
}

fn stdin_value() -> Outcome<String> {
    let bytes = std::io::stdin().bytes().collect::<Result<Vec<u8>, _>>().map_err(|e| e.to_string())?;
    String::from_utf8(bytes)
        .map(|s| s.trim_end_matches(['\n', '\r']).to_string())
        .map_err(|e| e.to_string())
}

pub fn get(paths: &Paths, path: &str, field: Option<&str>) -> Outcome<()> {
    let fields = fetch(paths, path)?.ok_or_else(|| format!("no secret at {path}"))?;
    match field {
        Some(name) => fields.get(name).map(print_value).ok_or_else(|| format!("{path} has no field {name}")),
        None => serde_json::to_string_pretty(&fields).map(|s| println!("{s}")).map_err(|e| e.to_string()),
    }
}

pub fn put(paths: &Paths, path: &str, field: &str) -> Outcome<()> {
    let value = stdin_value()?;
    let merged = fetch(paths, path)?
        .unwrap_or_default()
        .into_iter()
        .filter(|(name, _)| name != field)
        .chain([(field.to_string(), Value::String(value))])
        .collect::<Fields>();
    send_authed(paths, "POST", &kv_path("data", path), Some(json!({ "data": merged })))?;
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
