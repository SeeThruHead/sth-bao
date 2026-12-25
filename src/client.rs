use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub type Outcome<T> = Result<T, String>;

const DEFAULT_ADDR: &str = "https://bao.sthloc.vip";
const ANSWER_WITHIN: Duration = Duration::from_secs(5);
pub const FRESH_FOR_SECONDS: u64 = 300;

pub enum ApiError {
    NotFound,
    Forbidden(String),
    Failed(String),
}

impl From<ApiError> for String {
    fn from(error: ApiError) -> String {
        match error {
            ApiError::NotFound => "OpenBao answered 404: nothing there".to_string(),
            ApiError::Forbidden(detail) => format!("OpenBao answered 403: {detail}"),
            ApiError::Failed(message) => message,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct CachedToken {
    token: String,
    expires: u64,
}

pub struct Paths {
    pub config: PathBuf,
    pub cache: PathBuf,
    pub ssh: PathBuf,
}

pub fn paths() -> Outcome<Paths> {
    let home = std::env::var("HOME").map(PathBuf::from).map_err(|_| "HOME is not set".to_string())?;
    Ok(Paths { config: home.join(".config/openbao"), cache: home.join(".cache/sth-bao"), ssh: home.join(".ssh") })
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn read_trimmed(path: &Path) -> Outcome<String> {
    fs::read_to_string(path).map(|s| s.trim().to_string()).map_err(|e| format!("cannot read {}: {e}", path.display()))
}

pub fn write_private(path: &Path, contents: &str) -> Outcome<()> {
    let parent = path.parent().ok_or("path has no parent")?;
    fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .and_then(|mut f| f.write_all(contents.as_bytes()))
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

fn addr() -> String {
    std::env::var("BAO_ADDR").unwrap_or_else(|_| DEFAULT_ADDR.to_string())
}

fn error_detail(response: ureq::Response) -> String {
    let body = response.into_string().unwrap_or_default();
    serde_json::from_str::<Value>(&body).ok().and_then(|v| v.get("errors").cloned()).map(|e| e.to_string()).unwrap_or(body)
}

fn api_error(error: ureq::Error) -> ApiError {
    match error {
        ureq::Error::Status(404, _) => ApiError::NotFound,
        ureq::Error::Status(403, response) => ApiError::Forbidden(error_detail(response)),
        ureq::Error::Status(code, response) => ApiError::Failed(format!("OpenBao answered {code}: {}", error_detail(response))),
        other => ApiError::Failed(format!("cannot reach OpenBao: {other}")),
    }
}

pub fn send(method: &str, path: &str, token: Option<&str>, body: Option<Value>) -> Result<Value, ApiError> {
    let request = ureq::request(method, &format!("{}/v1/{path}", addr())).timeout(ANSWER_WITHIN);
    let authed = match token {
        Some(t) => request.set("X-Vault-Token", t),
        None => request,
    };
    let response = match body {
        Some(b) => authed.send_json(b),
        None => authed.call(),
    }
    .map_err(api_error)?;
    match response.status() {
        204 => Ok(Value::Null),
        _ => response.into_json::<Value>().map_err(|e| ApiError::Failed(format!("unreadable answer: {e}"))),
    }
}

pub fn send_authed(paths: &Paths, method: &str, path: &str, body: Option<Value>) -> Result<Value, ApiError> {
    let token = token(paths).map_err(ApiError::Failed)?;
    send(method, path, Some(&token), body)
}

fn cached_token(paths: &Paths) -> Option<String> {
    fs::read_to_string(paths.cache.join("token.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<CachedToken>(&s).ok())
        .filter(|c| c.expires > now() + FRESH_FOR_SECONDS)
        .map(|c| c.token)
}

fn login(paths: &Paths) -> Outcome<String> {
    let role_id = read_trimmed(&paths.config.join("role-id"))?;
    let secret_id = read_trimmed(&paths.config.join("secret-id"))?;
    let answer = send("POST", "auth/approle/login", None, Some(json!({ "role_id": role_id, "secret_id": secret_id })))?;
    let auth = answer.get("auth").ok_or("login answer has no auth")?;
    let token = auth.get("client_token").and_then(Value::as_str).ok_or("login answer has no token")?.to_string();
    let lease = auth.get("lease_duration").and_then(Value::as_u64).unwrap_or(0);
    let cached = CachedToken { token: token.clone(), expires: now() + lease };
    write_private(&paths.cache.join("token.json"), &serde_json::to_string(&cached).map_err(|e| e.to_string())?)?;
    Ok(token)
}

pub fn token(paths: &Paths) -> Outcome<String> {
    cached_token(paths).map_or_else(|| login(paths), Ok)
}
