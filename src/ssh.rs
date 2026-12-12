use crate::client::{now, read_trimmed, send_authed, write_private, Outcome, Paths, FRESH_FOR_SECONDS};
use serde_json::{json, Value};
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const CERT_SECONDS: u64 = 3600;

struct Credential {
    key: PathBuf,
    cert: PathBuf,
}

fn agent_key(paths: &Paths) -> Outcome<PathBuf> {
    let key = paths.ssh.join("openbao-agent");
    if key.exists() {
        return Ok(key);
    }
    let status = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "openbao-agent", "-f"])
        .arg(&key)
        .status()
        .map_err(|e| format!("cannot run ssh-keygen: {e}"))?;
    status.success().then_some(key).ok_or_else(|| "ssh-keygen failed".to_string())
}

fn expiry_file(cert: &Path) -> PathBuf {
    cert.with_extension("expires")
}

fn is_fresh(cert: &Path) -> bool {
    fs::read_to_string(expiry_file(cert))
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .is_some_and(|expires| expires > now() + FRESH_FOR_SECONDS)
}

fn sign(paths: &Paths, key: &Path, user: &str) -> Outcome<String> {
    let public_key = read_trimmed(&key.with_extension("pub"))?;
    let body =
        json!({ "public_key": public_key, "valid_principals": user, "cert_type": "user", "ttl": format!("{CERT_SECONDS}s") });
    send_authed(paths, "POST", &format!("ssh/sign/{user}"), Some(body))?
        .pointer("/data/signed_key")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| "signing answer has no certificate".to_string())
}

fn credential(paths: &Paths, user: &str) -> Outcome<Credential> {
    let key = agent_key(paths)?;
    let cert = paths.ssh.join(format!("openbao-agent-{user}-cert.pub"));
    if is_fresh(&cert) {
        return Ok(Credential { key, cert });
    }
    write_private(&cert, &sign(paths, &key, user)?)?;
    write_private(&expiry_file(&cert), &(now() + CERT_SECONDS).to_string())?;
    Ok(Credential { key, cert })
}

fn options(credential: &Credential) -> Vec<String> {
    vec![
        "-i".into(),
        credential.key.display().to_string(),
        "-o".into(),
        format!("CertificateFile={}", credential.cert.display()),
        "-o".into(),
        "IdentitiesOnly=yes".into(),
    ]
}

fn user_of(target: &str) -> Outcome<&str> {
    target
        .split_once('@')
        .map(|(user, _)| user)
        .filter(|user| !user.is_empty())
        .ok_or_else(|| format!("{target}: give user@host"))
}

pub fn connect(paths: &Paths, target: &str, args: &[String]) -> Outcome<()> {
    let credential = credential(paths, user_of(target)?)?;
    let error = Command::new("ssh").args(options(&credential)).arg(target).args(args).exec();
    Err(format!("cannot run ssh: {error}"))
}

pub fn print_options(paths: &Paths, user: &str) -> Outcome<()> {
    println!("{}", options(&credential(paths, user)?).join(" "));
    Ok(())
}
