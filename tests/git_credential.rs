mod common;

use common::{sth_bao, FakeServer, Request, Run, CACHED_BAO_TOKEN};
use serde_json::json;
use std::process::Output;

const ISSUED: &str = r#"{"_tag":"Exit","requestId":"0","exit":{"_tag":"Success","value":{"token":"repo-jwt","access":"write","expiresAt":1797647230}}}"#;
const REFUSED: &str = r#"{"_tag":"Exit","requestId":"0","exit":{"_tag":"Failure","cause":[{"_tag":"Fail","error":{"_tag":"Refused","message":"this machine may not write sth/secret"}}]}}"#;

fn gate_answers(request: &Request) -> (u16, String) {
    match request.body.as_ref().and_then(|body| body.pointer("/payload/repo")).and_then(|repo| repo.as_str()) {
        Some("sth/secret") => (200, format!("{REFUSED}\n")),
        _ => (200, format!("{ISSUED}\n")),
    }
}

fn sth_bao_with_gate(gate: &FakeServer, home_name: &str, args: &[&str], stdin: &str) -> Output {
    sth_bao(Run { env: &[("GIT_GATE_ORIGINS", &gate.addr), ("BAO_ADDR", "http://127.0.0.1:9")], home_name, args, stdin })
}

fn git_asks(gate: &FakeServer, path: &str) -> String {
    let (protocol, host) = gate.addr.split_once("://").expect("gate address has a scheme");
    format!("protocol={protocol}\nhost={host}\npath={path}\n\n")
}

fn issue_request(repo: &str) -> Request {
    Request {
        method: "POST".to_string(),
        path: "/_gate/rpc".to_string(),
        body: Some(json!({
            "_tag": "Request",
            "id": "0",
            "tag": "IssueRepoToken",
            "payload": { "repo": repo, "access": "write", "baoToken": CACHED_BAO_TOKEN },
            "headers": []
        })),
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

#[test]
fn get_answers_with_a_token_for_the_repo_git_asked_about() {
    let gate = FakeServer::start(gate_answers);
    let output = sth_bao_with_gate(&gate, "get", &["git-credential", "get"], &git_asks(&gate, "sth/git-gate-scratch.git"));
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(stdout(&output), "username=git-gate\npassword=repo-jwt\npassword_expiry_utc=1797647230\n");
    assert_eq!(gate.received(), vec![issue_request("sth/git-gate-scratch")]);
}

#[test]
fn get_takes_a_path_with_a_leading_slash_and_no_git_suffix() {
    let gate = FakeServer::start(gate_answers);
    let output = sth_bao_with_gate(&gate, "get-plain-path", &["git-credential", "get"], &git_asks(&gate, "/sth/homelab"));
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(gate.received(), vec![issue_request("sth/homelab")]);
}

#[test]
fn get_for_another_host_prints_nothing_and_asks_nobody() {
    let gate = FakeServer::start(gate_answers);
    let request = "protocol=https\nhost=github.com\npath=sth/homelab.git\n\n";
    let output = sth_bao_with_gate(&gate, "get-other-host", &["git-credential", "get"], request);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(stdout(&output), "");
    assert_eq!(gate.received(), vec![]);
}

#[test]
fn get_without_a_single_repo_path_prints_nothing() {
    let gate = FakeServer::start(gate_answers);
    let output = sth_bao_with_gate(&gate, "get-no-repo", &["git-credential", "get"], &git_asks(&gate, "sth/homelab/info/refs"));
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(stdout(&output), "");
    assert_eq!(gate.received(), vec![]);
}

#[test]
fn store_and_erase_do_nothing() {
    let gate = FakeServer::start(gate_answers);
    let request = git_asks(&gate, "sth/homelab.git");
    let outputs =
        ["store", "erase"].map(|operation| sth_bao_with_gate(&gate, operation, &["git-credential", operation], &request));
    assert!(outputs.iter().all(|output| output.status.success() && output.stdout.is_empty()));
    assert_eq!(gate.received(), vec![]);
}

#[test]
fn a_refusal_fails_with_the_gates_reason_and_prints_no_credential() {
    let gate = FakeServer::start(gate_answers);
    let output = sth_bao_with_gate(&gate, "get-refused", &["git-credential", "get"], &git_asks(&gate, "sth/secret.git"));
    assert!(!output.status.success());
    assert_eq!(stdout(&output), "");
    assert!(String::from_utf8_lossy(&output.stderr).contains("this machine may not write sth/secret"));
}

#[test]
fn git_token_prints_only_the_token() {
    let gate = FakeServer::start(gate_answers);
    let output = sth_bao_with_gate(&gate, "git-token", &["git-token", "sth/homelab"], "");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(stdout(&output), "repo-jwt\n");
    assert_eq!(gate.received(), vec![issue_request("sth/homelab")]);
}

#[test]
fn git_token_refuses_something_that_is_not_owner_and_name() {
    let gate = FakeServer::start(gate_answers);
    let output = sth_bao_with_gate(&gate, "git-token-bad", &["git-token", "homelab"], "");
    assert!(!output.status.success());
    assert_eq!(gate.received(), vec![]);
}
