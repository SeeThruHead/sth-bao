use crate::client::{token, Outcome, Paths};
use serde_json::{json, Value};

const DEFAULT_ORIGINS: &str = "https://git.sthloc.vip";
const RPC_PATH: &str = "/_gate/rpc";

struct Target {
    origin: String,
    repo: String,
}

struct Issued {
    token: String,
    expires_at: u64,
}

fn origins() -> Vec<String> {
    std::env::var("GIT_GATE_ORIGINS")
        .unwrap_or_else(|_| DEFAULT_ORIGINS.to_string())
        .split(',')
        .map(|origin| origin.trim().trim_end_matches('/').to_string())
        .filter(|origin| !origin.is_empty())
        .collect()
}

fn is_name(part: &str) -> bool {
    !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
}

fn repo_of(path: &str) -> Option<String> {
    let trimmed = path.trim_start_matches('/');
    let repo = trimmed.strip_suffix(".git").unwrap_or(trimmed);
    let parts = repo.split('/').collect::<Vec<_>>();
    (parts.len() == 2 && parts.iter().all(|part| is_name(part))).then(|| repo.to_string())
}

fn field(request: &str, name: &str) -> Option<String> {
    request.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix('=').map(str::to_string))
}

fn served_target(request: &str, served_origins: &[String]) -> Option<Target> {
    let origin = format!("{}://{}", field(request, "protocol")?, field(request, "host")?);
    let repo = repo_of(&field(request, "path")?)?;
    served_origins.contains(&origin).then_some(Target { origin, repo })
}

fn rpc_request(repo: &str, bao_token: &str) -> String {
    let payload = json!({ "repo": repo, "access": "write", "baoToken": bao_token });
    format!("{}\n", json!({ "_tag": "Request", "id": "0", "tag": "IssueRepoToken", "payload": payload, "headers": [] }))
}

fn gate_error(origin: &str, error: ureq::Error) -> String {
    match error {
        ureq::Error::Status(code, response) => {
            format!("git-gate at {origin} answered {code}: {}", response.into_string().unwrap_or_default())
        }
        other => format!("cannot reach git-gate at {origin}: {other}"),
    }
}

fn refusal(exit: &Value) -> String {
    let message = exit.pointer("/cause/0/error/message").and_then(Value::as_str);
    format!("git-gate refused: {}", message.map_or_else(|| exit.to_string(), str::to_string))
}

fn issued_from_success(value: &Value) -> Outcome<Issued> {
    let token = value.get("token").and_then(Value::as_str).ok_or("git-gate's answer has no token")?.to_string();
    let expires_at = value.get("expiresAt").and_then(Value::as_u64).ok_or("git-gate's answer has no expiresAt")?;
    Ok(Issued { token, expires_at })
}

fn issued_from_rpc_answer(answer: &str) -> Outcome<Issued> {
    let exit = answer
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|message| message.get("_tag").and_then(Value::as_str) == Some("Exit"))
        .and_then(|message| message.get("exit").cloned())
        .ok_or("git-gate sent no answer")?;
    match exit.get("_tag").and_then(Value::as_str) {
        Some("Success") => issued_from_success(&exit["value"]),
        _ => Err(refusal(&exit)),
    }
}

fn issue(paths: &Paths, target: &Target) -> Outcome<Issued> {
    let bao_token = token(paths)?;
    let answer = ureq::post(&format!("{}{RPC_PATH}", target.origin))
        .set("Content-Type", "application/ndjson")
        .send_string(&rpc_request(&target.repo, &bao_token))
        .map_err(|error| gate_error(&target.origin, error))?
        .into_string()
        .map_err(|e| format!("unreadable answer from git-gate: {e}"))?;
    issued_from_rpc_answer(&answer)
}

fn stdin_request() -> Outcome<String> {
    std::io::read_to_string(std::io::stdin()).map_err(|e| format!("cannot read git's request from stdin: {e}"))
}

pub fn answer_get(paths: &Paths) -> Outcome<()> {
    let Some(target) = served_target(&stdin_request()?, &origins()) else {
        return Ok(());
    };
    let issued = issue(paths, &target)?;
    println!("username=git-gate\npassword={}\npassword_expiry_utc={}", issued.token, issued.expires_at);
    Ok(())
}

pub fn print_token(paths: &Paths, repo: &str) -> Outcome<()> {
    let repo = repo_of(repo).ok_or_else(|| format!("{repo} is not a repo as owner/name"))?;
    let origin = origins().into_iter().next().ok_or("GIT_GATE_ORIGINS is empty")?;
    let issued = issue(paths, &Target { origin, repo })?;
    println!("{}", issued.token);
    Ok(())
}
