use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{SystemTime, UNIX_EPOCH};

pub const CACHED_BAO_TOKEN: &str = "test-token";

#[derive(Debug, PartialEq)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub body: Option<Value>,
}

pub struct FakeServer {
    pub addr: String,
    requests: Receiver<Request>,
}

impl FakeServer {
    pub fn start(respond: fn(&Request) -> (u16, String)) -> FakeServer {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fake server");
        let addr = format!("http://{}", listener.local_addr().expect("fake server address"));
        let (sender, requests) = channel();
        std::thread::spawn(move || listener.incoming().map_while(Result::ok).for_each(|stream| answer(stream, respond, &sender)));
        FakeServer { addr, requests }
    }

    pub fn received(&self) -> Vec<Request> {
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

fn answer(mut stream: TcpStream, respond: fn(&Request) -> (u16, String), sender: &Sender<Request>) {
    let request = read_request(&stream);
    let (status, body) = respond(&request);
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
    std::fs::write(cache.join("token.json"), json!({ "token": CACHED_BAO_TOKEN, "expires": expires }).to_string())
        .expect("write cached token");
    home
}

pub struct Run<'a> {
    pub env: &'a [(&'a str, &'a str)],
    pub home_name: &'a str,
    pub args: &'a [&'a str],
    pub stdin: &'a str,
}

pub fn sth_bao(Run { env, home_name, args, stdin }: Run) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sth-bao"))
        .args(args)
        .env("HOME", home_with_cached_token(home_name))
        .envs(env.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start sth-bao");
    child.stdin.take().expect("stdin").write_all(stdin.as_bytes()).expect("write stdin");
    child.wait_with_output().expect("run sth-bao")
}
