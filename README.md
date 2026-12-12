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
```

- Credentials: `~/.config/openbao/role-id` and `secret-id` (mode 600), one pair per machine.
- Tokens last an hour and are cached in `~/.cache/sth-bao/token.json` (mode 600) until five minutes before
  they expire.
- SSH uses its own key, `~/.ssh/openbao-agent`, made on first use and listed in no `authorized_keys`: it only
  works with a certificate. Certificates are cached next to it as `openbao-agent-<user>-cert.pub`.
- `BAO_ADDR` overrides the server address.

Paths are relative to the `kv/` engine; what a machine may read is set by its policies in the homelab repo
(`hosts/ubuntu-docker/openbao/`).

## Build

`cargo install --path .` on macOS. For Linux, a static binary that runs on every distribution:

```sh
docker run --rm -v "$PWD:/src" -w /src rust:1-alpine sh -c 'apk add -q musl-dev && cargo build --release --target-dir target/musl'
```
