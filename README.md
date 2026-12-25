# sth-bao

Gets secrets, database logins and SSH certificates from the homelab's OpenBao (`bao.sthloc.vip`) for an
agent, using its machine's AppRole, so nobody handles tokens by hand.

```sh
sth-bao get shared/gitea/admin token          # one field's value
sth-bao get shared/gitea/admin                # every field, as JSON
sth-bao put shared/gitea/admin token < file   # set one field from stdin, keep the rest
sth-bao put service/x token --replace < file  # write only this field, no read first; drops the rest
sth-bao list shared/
eval "$(sth-bao db health-ro | sed 's/^/export /')"   # one-hour Postgres login
sth-bao ssh sth@192.168.0.29 -- uptime        # one-hour SSH certificate, then ssh
rsync -e "ssh $(sth-bao ssh-args sth)" ...    # the same certificate for other tools
sth-bao token                                 # a token, for tools that need one
sth-bao git-token sth/homelab                 # a ten-minute git-gate token for one repo
sth-bao with moon-cache MOON_CACHE_TOKEN -- moon run a:b   # a one-scope token, for this command only
```

## git through git-gate

`sth-bao git-credential` is a git credential helper for git-gate (`git.sthloc.vip`), which gives short-lived
tokens that each cover one repo:

```ini
[credential "https://git.sthloc.vip"]
	useHttpPath = true
	helper =
	helper = !sth-bao git-credential
```

- On `get` it answers only for the gate's origins (`GIT_GATE_ORIGINS`, comma separated, default
  `https://git.sthloc.vip`) and only when git names a single repo as `owner/name`; anything else gets no answer.
- It asks git-gate's `IssueRepoToken` for write access with this machine's OpenBao token, and prints
  `username=git-gate`, the token as the password and its expiry. Whether the machine may write is OpenBao
  policy on `git/<owner>/<repo>`.
- `store` and `erase` do nothing: the next `get` asks for a fresh token.
- For the Gitea API through the gate, `git-token` prints the same kind of token. The gate takes it only as
  Basic auth, user `git-gate` and the token as the password, never as `Authorization: token`.

- Credentials: `~/.config/openbao/role-id` and `secret-id` (mode 600), one pair per machine.
- Tokens last an hour and are cached in `~/.cache/sth-bao/token.json` (mode 600) until five minutes before
  they expire.
- SSH uses its own key, `~/.ssh/openbao-agent`, made on first use and listed in no `authorized_keys`: it only
  works with a certificate. Certificates are cached next to it as `openbao-agent-<user>-cert.pub`.
- `BAO_ADDR` overrides the server address.

Paths are relative to the `kv/` engine; what a machine may read is set by its policies in the homelab repo
(`hosts/ubuntu-docker/openbao/`).

## One token for one command

`sth-bao with <scope> <VARIABLE> -- <command>` asks OpenBao for a token that opens only that scope (the token role
`auth/token/roles/<scope>`), puts it in the variable for that command alone, and becomes the command. When OpenBao
refuses, is down or takes more than five seconds, it says so and the command runs without the variable. A value the
caller already set, such as a CI job's own token, is kept and OpenBao is not asked.

## Build

`cargo install --path .` on macOS. For Linux, a static binary that runs on every distribution:

```sh
docker run --rm -v "$PWD:/src" -w /src rust:1-alpine sh -c 'apk add -q musl-dev && cargo build --release --target-dir target/musl'
```
