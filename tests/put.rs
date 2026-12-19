mod common;

use common::{sth_bao, FakeServer, Request, Run};
use serde_json::{json, Value};
use std::process::Output;

const SECRET_ALREADY_STORED: &str = r#"{"data":{"data":{"token":"old","owner":"homelab"}}}"#;

fn create_update_only(request: &Request) -> (u16, String) {
    match request.method.as_str() {
        "GET" => (403, r#"{"errors":["permission denied"]}"#.to_string()),
        "POST" => (200, r#"{"data":{"version":2}}"#.to_string()),
        _ => (404, r#"{"errors":[]}"#.to_string()),
    }
}

fn read_create_update(request: &Request) -> (u16, String) {
    match request.method.as_str() {
        "GET" => (200, SECRET_ALREADY_STORED.to_string()),
        "POST" => (200, r#"{"data":{"version":2}}"#.to_string()),
        _ => (404, r#"{"errors":[]}"#.to_string()),
    }
}

fn put(bao: &FakeServer, home_name: &str, args: &[&str], stdin: &str) -> Output {
    sth_bao(Run { env: &[("BAO_ADDR", &bao.addr)], home_name, args, stdin })
}

fn write_of(fields: Value) -> Request {
    Request { method: "POST".to_string(), path: "/v1/kv/data/service/demo".to_string(), body: Some(json!({ "data": fields })) }
}

#[test]
fn replace_writes_only_the_field_without_reading_where_reads_are_refused() {
    let bao = FakeServer::start(create_update_only);
    let output = put(&bao, "replace", &["put", "service/demo", "token", "--replace"], "new\n");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(bao.received(), vec![write_of(json!({ "token": "new" }))]);
}

#[test]
fn replace_drops_fields_the_secret_already_had() {
    let bao = FakeServer::start(read_create_update);
    let output = put(&bao, "replace-readable", &["put", "service/demo", "token", "--replace"], "new");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(bao.received(), vec![write_of(json!({ "token": "new" }))]);
}

#[test]
fn default_put_keeps_the_other_fields() {
    let bao = FakeServer::start(read_create_update);
    let output = put(&bao, "merge", &["put", "service/demo", "token"], "new");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let requests = bao.received();
    assert_eq!(requests.iter().map(|r| r.method.as_str()).collect::<Vec<_>>(), ["GET", "POST"]);
    assert_eq!(requests.last(), Some(&write_of(json!({ "owner": "homelab", "token": "new" }))));
}

#[test]
fn default_put_refused_a_read_suggests_replace_and_writes_nothing() {
    let bao = FakeServer::start(create_update_only);
    let output = put(&bao, "merge-refused", &["put", "service/demo", "token"], "new");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("put --replace"));
    assert!(bao.received().iter().all(|r| r.method != "POST"));
}
