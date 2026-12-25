use crate::client::{send_authed, Outcome, Paths};
use serde_json::{json, Value};
use std::os::unix::process::CommandExt;
use std::process::Command;

fn is_scope_name(scope: &str) -> bool {
    !scope.is_empty() && scope.chars().all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))
}

fn mint(paths: &Paths, scope: &str) -> Outcome<String> {
    let answer = send_authed(paths, "POST", &format!("auth/token/create/{scope}"), Some(json!({})))?;
    let token = answer.pointer("/auth/client_token").and_then(Value::as_str);
    token.map(str::to_string).ok_or_else(|| "OpenBao's answer has no token".to_string())
}

fn given_by_the_caller(variable: &str) -> Option<String> {
    std::env::var(variable).ok().filter(|value| !value.is_empty())
}

fn minted_or_reported(paths: &Paths, scope: &str, variable: &str) -> Option<String> {
    mint(paths, scope).inspect_err(|reason| eprintln!("sth-bao: running without {variable}: {reason}")).ok()
}

pub fn run_with(paths: &Paths, scope: &str, variable: &str, program: &[String]) -> Outcome<()> {
    if !is_scope_name(scope) {
        return Err(format!("{scope} is not a scope name"));
    }
    let (name, args) = program.split_first().ok_or("no command given after --")?;
    let token = given_by_the_caller(variable).or_else(|| minted_or_reported(paths, scope, variable));
    let error = Command::new(name).args(args).env_remove(variable).envs(token.map(|value| (variable, value))).exec();
    Err(format!("cannot run {name}: {error}"))
}
