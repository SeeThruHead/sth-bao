use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy)]
enum Policy {
    CreateUpdateOnly,
    ReadCreateUpdate,
}

#[derive(Debug, PartialEq)]
struct Request {
    method: String,
    path: String,
    body: Option<Value>,
}

struct FakeBao {
    addr: String,
    requests: Receiver<Request>,
}

const SECRET_ALREADY_STORED: &str = r#"{"data":{"data":{"token":"old","owner":"homelab"}}}"#;

impl FakeBao {
    fn start(policy: Policy) -> FakeBao {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fake OpenBao");
        let addr = format!("http://{}", listener.local_addr().expect("fake OpenBao address"));
        let (sender, requests) = channel();
        std::thread::spawn(move || listener.incoming().map_while(Result::ok).for_each(|stream| answer(stream, policy, &sender)));
        FakeBao { addr, requests }
    }

    fn received(&self) -> Vec<Request> {
        self.requests.try_iter().collect()
    }
}

fn read_request(stream: &TcpStream) -> Request {
    let mut reader = BufReader::new(stream);
    let head = (&mut reader).lines().map_while(Result::ok).take_while(|line| !line.is_empty()).collect::<Vec<_>>();
    let request_line = head.first().cloned().unwrap_or_default();
    let words = request_line.split_whitespace().map(str::to_string).collect::<Vec<_>>();
    let method = words.first().cloned().unwrap_or_default();
    let path = words.get(1).cloned().unwrap_or_default();
    let length = head
        .iter()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = vec![0; length];
    reader.read_exact(&mut body).expect("read request body");
    Request { method, path, body: serde_json::from_slice(&body).ok() }
}

fn response_for(request: &Request, policy: Policy) -> (u16, String) {
    match (request.method.as_str(), policy) {
        ("GET", Policy::CreateUpdateOnly) => (403, r#"{"errors":["permission denied"]}"#.to_string()),
        ("GET", Policy::ReadCreateUpdate) => (200, SECRET_ALREADY_STORED.to_string()),
        ("POST", _) => (200, r#"{"data":{"version":2}}"#.to_string()),
        _ => (404, r#"{"errors":[]}"#.to_string()),
    }
}

fn answer(mut stream: TcpStream, policy: Policy, sender: &Sender<Request>) {
    let request = read_request(&stream);
    let (status, body) = response_for(&request, policy);
    sender.send(request).expect("record request");
    let reply = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(reply.as_bytes()).expect("write response");
}

fn home_with_cached_token(name: &str) -> PathBuf {
    let home = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let cache = home.join(".cache/sth-bao");
    std::fs::create_dir_all(&cache).expect("create cache dir");
    let expires = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_secs() + 3600;
    std::fs::write(cache.join("token.json"), json!({ "token": "test-token", "expires": expires }).to_string())
        .expect("write cached token");
    home
}

fn sth_bao(bao: &FakeBao, home_name: &str, args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sth-bao"))
        .args(args)
        .env("HOME", home_with_cached_token(home_name))
        .env("BAO_ADDR", &bao.addr)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start sth-bao");
    child.stdin.take().expect("stdin").write_all(stdin.as_bytes()).expect("write stdin");
    child.wait_with_output().expect("run sth-bao")
}

fn write_of(fields: Value) -> Request {
    Request { method: "POST".to_string(), path: "/v1/kv/data/service/demo".to_string(), body: Some(json!({ "data": fields })) }
}

#[test]
fn replace_writes_only_the_field_without_reading_where_reads_are_refused() {
    let bao = FakeBao::start(Policy::CreateUpdateOnly);
    let output = sth_bao(&bao, "replace", &["put", "service/demo", "token", "--replace"], "new\n");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(bao.received(), vec![write_of(json!({ "token": "new" }))]);
}

#[test]
fn replace_drops_fields_the_secret_already_had() {
    let bao = FakeBao::start(Policy::ReadCreateUpdate);
    let output = sth_bao(&bao, "replace-readable", &["put", "service/demo", "token", "--replace"], "new");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(bao.received(), vec![write_of(json!({ "token": "new" }))]);
}

#[test]
fn default_put_keeps_the_other_fields() {
    let bao = FakeBao::start(Policy::ReadCreateUpdate);
    let output = sth_bao(&bao, "merge", &["put", "service/demo", "token"], "new");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let requests = bao.received();
    assert_eq!(requests.iter().map(|r| r.method.as_str()).collect::<Vec<_>>(), ["GET", "POST"]);
    assert_eq!(requests.last(), Some(&write_of(json!({ "owner": "homelab", "token": "new" }))));
}

#[test]
fn default_put_refused_a_read_suggests_replace_and_writes_nothing() {
    let bao = FakeBao::start(Policy::CreateUpdateOnly);
    let output = sth_bao(&bao, "merge-refused", &["put", "service/demo", "token"], "new");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("put --replace"));
    assert!(bao.received().iter().all(|r| r.method != "POST"));
}
