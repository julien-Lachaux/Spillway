# Installing and updating the binaries

`spillway-env install` puts the binaries an environment needs at one version, taken from the
GitHub releases of Spillway. Linux only.

| Environment | Who runs it | Where |
| --- | --- | --- |
| Remote | root | `/usr/local/bin`, not writable by the agents |
| Local (workstation) | the operator, without root | `~/.local/bin` |

Each environment gets the binaries of its roles:

| Role | Binaries |
| --- | --- |
| every role | `spillway-env`, `spillway-log` |
| `sensei` | `spillway`, `spillway-project` |
| `runner` | `spillway-project` |
| `orchestrator` | `spillway-orchestrator` |

The roles are those of the environment's settings. `--roles` is only for an environment that
declares none yet.

## First install

No binary is there yet: download `spillway-env` alone, check it, and let it do the rest. On a
remote environment, do this as root (from the operator account, `su -`; see the [operator
account](../scripts/vps-dev-setup/README.md#operator-account)), so that the folder below is root's.

```bash
VERSION=x.y.z                      # an exact version, never "latest"
base=https://github.com/julien-Lachaux/Spillway/releases/download/v$VERSION
cd "$(mktemp -d)"
curl --fail --location -O "$base/spillway-env" -O "$base/checksums.txt"
grep ' spillway-env$' checksums.txt | sha256sum --check --strict &&
  chmod +x spillway-env &&
  ./spillway-env install --version "$VERSION" --roles dev
```

## Update

```bash
spillway-env install --version x.y.z      # as root on a remote environment
```

## What it guarantees

- Every binary is compared with the release's `checksums.txt` and must answer `--version` with
  the version asked for. One failure and nothing is replaced.
- It never goes back to an older version. Remove the files first to force that.
- It only replaces files it installed (recorded in `/var/lib/spillway/installed.json`, or
  `~/.local/state/spillway/installed.json`). Anything else, such as the Bash `spillway-env`,
  stops the install: move it away yourself.
- A binary no role needs any more is named, not removed.

Releases are not signed: the checksum catches a damaged or swapped download, not a release
that was itself tampered with.

## Unattended updates

On a remote environment, the root service set up by `spillway-env setup` runs
`spillway-env self-update`, which checks a signature, then the checksums, and rolls back a
binary that does not answer. It installs nothing until the public key of the releases is in
`/etc/spillway/release.pub`, and the release job does not sign yet. See
[requests and the update service](spillway-env.md#requests-and-the-update-service).

For a project's CI, see [spillway-project](spillway-project.md#ci).
