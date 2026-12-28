# Installing and updating the binaries

[Français](../fr/install.md)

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

The roles are those of the environment's settings. `--roles` is for the first install, when they
declare none yet: once the binaries are in place, `install` writes the roles there, and
`spillway-env setup` keeps them. To change them later, see the end
of the [first install](#first-install).

On a remote environment, `install` does not create the settings file (`bootstrap.sh` does). Without
one, it says that the roles are still to be declared.

Do not mount its disks with the `discard` option in `/etc/fstab`: deleting containers and volumes then
waits for the disk. Use the weekly trim instead: `systemctl enable --now fstrim.timer`, as root.

## First install

No binary is there yet: download `spillway-env` alone, check it, and let it do the rest. On a
remote environment, do this as root (from the operator account, `su -`; see the [operator
account](../../scripts/vps-dev-setup/README.md#operator-account)), so that the folder below is root's.

```bash
VERSION=x.y.z                      # an exact version, never "latest"
ROLES=dev                          # or dev,orchestrator; on a workstation: sensei,dev
base=https://github.com/julien-Lachaux/Spillway/releases/download/v$VERSION
cd "$(mktemp -d)"
file=spillway-env                  # on ARM64: spillway-env-aarch64-unknown-linux-gnu
curl --fail --location -O "$base/$file" -O "$base/checksums.txt"
grep " $file\$" checksums.txt | sha256sum --check --strict &&
  chmod +x "$file" &&
  "./$file" install --version "$VERSION" --roles "$ROLES"
```

`install` declares these roles, and [`setup`](spillway-env.md), run next, keeps them. To change them
later: `spillway env set-roles <name> dev,orchestrator` from the workstation, or `spillway-env
environment request-roles` on a workstation itself.

## Update

```bash
spillway-env install --version x.y.z      # as root on a remote environment
```

`spillway env versions`, on the workstation, says which environments have a newer release to
install ([states](environments.md#commands)).

**When the new version is the first that asks for trusted repositories**, go in this order:

1. On each environment, fill [`SPILLWAY_TRUSTED_REPOS`](spillway-env.md#settings) with the repositories whose
   agents may run in the `standard` mode. An older version ignores it.
   On a remote environment these repositories stay trusted when the operator account takes over
   [the list](spillway-env.md#trusted-repositories).
2. Update `spillway-env` on each environment.
3. Update the orchestrator.

After that, change the list with `spillway-env trust add|remove`, not in the settings.

In another order, the agents of the projects in the `standard` mode stop until it is done.

## What it guarantees

- Every binary is compared with the release's `checksums.txt` and must answer `--version` with
  the version asked for. One failure and nothing is replaced.
- It never goes back to an older version. Remove the files first to force that.
- It only replaces files it installed (recorded in `/var/lib/spillway/installed.json`, or
  `~/.local/state/spillway/installed.json`). Anything else, such as the Bash `spillway-env`,
  stops the install: move it away yourself.
- A binary no role needs any more is named, not removed.
- The licences of the software in the binaries go in `/usr/local/share/doc/spillway/THIRD-PARTY-LICENSES.txt`,
  or under `~/.local/share` on a workstation. Updates replace them too.

## The signature of the release

Once root has put the [release public key](releases.md#2-the-public-key-on-each-environment) in
`/etc/spillway/release.pub`, `install` also wants `checksums.txt.minisig`: a signature of
`checksums.txt` by that key, naming `v<version>`. It is the check `self-update` makes, on a
workstation too.

| `/etc/spillway/release.pub` | What `install` does |
| --- | --- |
| Holds the key | Installs a release signed with it. A missing or wrong signature installs nothing. |
| There, but not a usable key | Installs nothing (`not_configured`). |
| Absent | Checks the checksums only, and says `signature not checked` (`"signature": "not_checked"` with `--json`). |

Without the signature, the checksum catches a damaged or swapped download, not a release that
was itself tampered with. A release published without a signature cannot be installed on a
machine that has the key.

`install` cannot check the `spillway-env` you downloaded by hand to run it. To check that one
too, with [minisign](https://jedisct1.github.io/minisign/) 2 or later and the public key in
`release.pub`, download `checksums.txt.minisig`, then before anything else:

```bash
minisign -V -p release.pub -m checksums.txt -x checksums.txt.minisig   # the trusted comment must name v$VERSION
```

Debian 13 ships minisign 0.12, which [cannot check it](releases.md#1-the-key): check on the
workstation, then copy the binary to the environment.

## Unattended updates

On a remote environment, the root service set up by `spillway-env setup` runs
`spillway-env self-update`, which checks a signature, then the checksums, and rolls back a
binary that does not answer. It installs nothing until the public key of the releases is in
`/etc/spillway/release.pub` (see [releases](releases.md#2-the-public-key-on-each-environment)).
See
[requests and the update service](spillway-env.md#requests-and-the-update-service).

For a project's CI, see [spillway-project](spillway-project.md#ci).
