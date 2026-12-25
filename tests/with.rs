mod common;

use common::{sth_bao, FakeServer, Request, Run};
use serde_json::json;
use std::process::Output;
use std::time::{Duration, Instant};

const PRINT_THE_VARIABLE: [&str; 4] = ["sh", "-c", "echo \"[${CACHE_TOKEN-unset}] $1\"; exit 7", "sh"];

fn mints(_: &Request) -> (u16, String) {
    (200, json!({ "auth": { "client_token": "s.scoped", "lease_duration": 3600 } }).to_string())
}

fn refuses(_: &Request) -> (u16, String) {
    (403, r#"{"errors":["permission denied"]}"#.to_string())
}

fn never_answers(_: &Request) -> (u16, String) {
    std::thread::sleep(Duration::from_secs(60));
    (200, "{}".to_string())
}

fn with_scope(addr: &str, home_name: &str, extra_env: &[(&str, &str)]) -> Output {
    let env = [&[("BAO_ADDR", addr)], extra_env].concat();
    let args = [&["with", "moon-cache", "CACHE_TOKEN", "--"], &PRINT_THE_VARIABLE[..], &["an argument"]].concat();
    sth_bao(Run { env: &env, home_name, args: &args, stdin: "" })
}

fn printed(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

#[test]
fn the_command_gets_the_scoped_token_its_arguments_and_its_own_exit_code() {
    let bao = FakeServer::start(mints);
    let output = with_scope(&bao.addr, "with-mints", &[]);
    assert_eq!(printed(&output), "[s.scoped] an argument");
    assert_eq!(output.status.code(), Some(7));
    let expected =
        Request { method: "POST".to_string(), path: "/v1/auth/token/create/moon-cache".to_string(), body: Some(json!({})) };
    assert_eq!(bao.received(), vec![expected]);
}

#[test]
fn a_refusal_runs_the_command_without_the_variable_and_says_why() {
    let bao = FakeServer::start(refuses);
    let output = with_scope(&bao.addr, "with-refused", &[]);
    assert_eq!(printed(&output), "[unset] an argument");
    assert_eq!(output.status.code(), Some(7));
    assert!(String::from_utf8_lossy(&output.stderr).contains("running without CACHE_TOKEN: OpenBao answered 403"));
}

#[test]
fn no_server_runs_the_command_without_the_variable() {
    let output = with_scope("http://127.0.0.1:9", "with-no-server", &[]);
    assert_eq!(printed(&output), "[unset] an argument");
}

#[test]
fn a_server_that_hangs_holds_the_command_back_only_for_seconds() {
    let bao = FakeServer::start(never_answers);
    let started = Instant::now();
    let output = with_scope(&bao.addr, "with-hangs", &[]);
    assert_eq!(printed(&output), "[unset] an argument");
    assert!(started.elapsed() < Duration::from_secs(15), "took {:?}", started.elapsed());
}

#[test]
fn a_value_the_caller_already_gave_is_kept_and_openbao_is_not_asked() {
    let bao = FakeServer::start(mints);
    let output = with_scope(&bao.addr, "with-given", &[("CACHE_TOKEN", "from-the-ci-job")]);
    assert_eq!(printed(&output), "[from-the-ci-job] an argument");
    assert_eq!(bao.received(), vec![]);
}
