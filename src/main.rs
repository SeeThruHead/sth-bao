mod client;
mod gate;
mod kv;
mod scoped;
mod ssh;

use clap::{Parser, Subcommand, ValueEnum};
use client::{send_authed, Outcome, Paths};
use serde_json::{json, Value};
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "sth-bao", version, about = "Secrets, database logins and SSH certificates from the homelab's OpenBao")]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    #[command(about = "Print a KV secret: one field's raw value, or every field as JSON")]
    Get { path: String, field: Option<String> },
    #[command(about = "Set one field of a KV secret, reading the value from stdin; other fields are kept unless --replace")]
    Put {
        path: String,
        field: String,
        #[arg(
            long,
            help = "Replace the whole secret with only this field, without reading it first: any other fields are dropped. For paths this machine may write but not read"
        )]
        replace: bool,
    },
    #[command(about = "List the keys under a KV folder")]
    List { path: Option<String> },
    #[command(about = "Short-lived Postgres login for a database role, as PGUSER/PGPASSWORD lines (or JSON)")]
    Db {
        role: String,
        #[arg(long)]
        json: bool,
    },
    #[command(about = "SSH to user@host with a one-hour certificate; arguments after -- go to ssh")]
    Ssh {
        target: String,
        #[arg(last = true)]
        args: Vec<String>,
    },
    #[command(
        about = "Print ssh options (-i, CertificateFile) carrying a fresh certificate for user, for scp, rsync and the like"
    )]
    SshArgs { user: String },
    #[command(about = "Print a valid OpenBao token for this machine")]
    Token,
    #[command(
        about = "git credential helper for git-gate: answers get with a short-lived token for the one repo git asked about"
    )]
    GitCredential { operation: CredentialOperation },
    #[command(
        about = "Print a short-lived git-gate token for one repo (owner/name), for Gitea API calls: send it as Basic auth, user git-gate, password the token"
    )]
    GitToken { repo: String },
    #[command(
        about = "Run a command with a token for one scope (such as moon-cache) in an environment variable; without OpenBao it runs without the variable"
    )]
    With {
        scope: String,
        variable: String,
        #[arg(last = true, required = true)]
        program: Vec<String>,
    },
}

#[derive(Clone, ValueEnum)]
enum CredentialOperation {
    Get,
    Store,
    Erase,
}

fn main() -> ExitCode {
    match client::paths().and_then(|paths| run(&paths, Cli::parse().command)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("sth-bao: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(paths: &Paths, command: Cmd) -> Outcome<()> {
    match command {
        Cmd::Get { path, field } => kv::get(paths, &path, field.as_deref()),
        Cmd::Put { path, field, replace } => kv::put(paths, &path, &field, put_mode(replace)),
        Cmd::List { path } => kv::list(paths, path.as_deref().unwrap_or("")),
        Cmd::Db { role, json } => database_login(paths, &role, json),
        Cmd::Ssh { target, args } => ssh::connect(paths, &target, &args),
        Cmd::SshArgs { user } => ssh::print_options(paths, &user),
        Cmd::Token => client::token(paths).map(|t| println!("{t}")),
        Cmd::GitCredential { operation: CredentialOperation::Get } => gate::answer_get(paths),
        Cmd::GitCredential { operation: CredentialOperation::Store | CredentialOperation::Erase } => Ok(()),
        Cmd::GitToken { repo } => gate::print_token(paths, &repo),
        Cmd::With { scope, variable, program } => scoped::run_with(paths, &scope, &variable, &program),
    }
}

fn put_mode(replace: bool) -> kv::PutMode {
    match replace {
        true => kv::PutMode::ReplaceSecret,
        false => kv::PutMode::KeepOtherFields,
    }
}

fn database_login(paths: &Paths, role: &str, as_json: bool) -> Outcome<()> {
    let answer = send_authed(paths, "GET", &format!("database/creds/{role}"), None)?;
    let field = |name: &str| answer.pointer(&format!("/data/{name}")).and_then(Value::as_str).unwrap_or("").to_string();
    let lease = answer.get("lease_duration").and_then(Value::as_u64).unwrap_or(0);
    if as_json {
        println!("{}", json!({ "username": field("username"), "password": field("password"), "lease_seconds": lease }));
        return Ok(());
    }
    println!("PGUSER={}\nPGPASSWORD={}", field("username"), field("password"));
    Ok(())
}
