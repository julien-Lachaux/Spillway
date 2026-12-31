# spillway-project

[Français](../fr/spillway-project.md)

The base layer inside each project: it copies the files Spillway manages, pins the Spillway
version in `.spillway/lock.toml`, and checks that both are intact. Specification:
[spec-spillway-project.md](../../specs/spec-spillway-project.md).

It needs `git`, and `curl` for the commands that download.

## Commands

| Command | What it does | Network |
| --- | --- | --- |
| `init --version <x.y.z\|latest>` | Adopt Spillway: managed files, lock, hook. | Yes |
| `sync` | Restore the managed files of the pinned version. | Only if that version is not cached |
| `check [--rev <commit>]` | Verify the project. Read-only. | Never |
| `agents [--rev <commit>]` | List the [agents and conventions](#agents) of the project. Read-only. | Never |
| `upgrade --to <x.y.z\|latest>` | Move to a newer version. | Yes |
| `fetch [--rev <commit>]` | Put the pinned version in your cache, so that `check` can run. The project does not change. | Only if that version is not cached |
| `prune` | Remove old versions from your cache. | Never |
| `brief prompt` | Print the prompt that has a model describe the project. | Never |
| `brief import <file>` | Check the model's answer and write `.spillway/project.toml`; an agent or convention key the catalogue does not have is refused. | Never |
| `version` | One line of JSON. | Never |

All accept `--project-dir <path>`, `--json` and `--quiet`. None asks a question, commits,
stages or pushes. `latest` is the newest release that is not a pre-release, resolved when the
command runs; the lock records the exact number. `stable`, `lts` and ranges are refused.

The command on your `PATH` hands over to the version that must do the work: the pinned one for
`sync` and `check`, the requested one for `init` and `upgrade`.

On an environment, the pinned version is also the minimum for `spillway-env`: in a workspace
whose worktree pins a newer version than its own, `workspace up`, `agent start`, the test run and
the reading of changes answer `project_requires_newer`. Update `spillway-env` there. `workspace
down` and the other clean-up commands keep working.

## Adopting a project

```bash
spillway-project init --version latest
spillway-project brief prompt            # then 'brief import', to write .spillway/project.toml
git add -A && git commit
```

The prompt lists the keys of the [agent catalogue](../../specs/spec-agent-catalogue.md) that
`agents` and `conventions` accept. An answer with another key (`unknown_agent`,
`unknown_convention`) writes nothing: send the printed correction back to the model.

Until `.spillway/project.toml` exists, `check` fails with `definition_missing`.

`init` refuses, and writes nothing, when the project already has a lock
(`already_initialised`), still has the Spillway submodule (`submodule_present`, with the steps
to remove it), or has something else where a managed file goes (`path_conflict`, all listed).

On Windows, mark the hook executable before committing:
`git add --chmod=+x .spillway/hooks/pre-push`.

## Managed files

The list is not settled yet beyond the agents:

| File | What it is |
| --- | --- |
| `.spillway/agents/<key>.md` | One definition per [agent](#agents), active in the project or not. First version. |
| `.spillway/agent-instructions.md` | What every agent follows, conventions included. |
| `.spillway/hooks/pre-push` | The hook, for review. Git runs a copy (see below). |
| `.spillway/schema/project-definition.schema.json` | The definition schema (location may change). |

The brief prompt is not managed. Do not edit a managed file: `check` reports it and `sync`
restores it, losing the edit. A file the lock does not list is yours; `sync` and `upgrade` do
not overwrite it.

These files are under [MIT-0](../../crates/spillway-project/LICENSE-MIT-0), not under the Apache
License 2.0 of Spillway: commit and publish them without any notice. Your project keeps its own
license.

`sync` needs a lock it can read. After a merge conflict inside `.spillway/lock.toml`, restore
one side of the lock from Git first, then run `sync`.

## Agents

Spillway deduces the agents and conventions of a project from its definition, without a model:
`spillway-project agents` lists each one, active or not, with the reason (`--json` too). The
rules are in [spec-agent-catalogue.md](../../specs/spec-agent-catalogue.md).

- `project.surfaces` (`ui`, `service`, `library`, `cli`) picks the front and back side agents;
  without it, both.
- `tests.unit` turns `unit-tests` on; `tests.e2e` with `workspace.up` turns `e2e-tests` on.
- `agents.<key>.enabled` and `conventions.<key>.enabled` override the rules.

To add project rules to an agent or a convention, write `.spillway/overlays/<key>.md` (or the
path in `overlay`): UTF-8, at most 32 KiB, a regular file. It is yours: `spillway-project`
never writes it, and the desktop application [proposes a change of it](projects.md#agents-of-a-project)
only when you ask.
`check` also reports unknown keys, and warns about an overlay of an inactive agent
(`overlay_unused`) or a disabled agent that others need (`agent_dependency`).

## Rules

`.spillway/rules.toml` (optional, yours) says what starts by itself: on `push`, `pull-request` or
`schedule`, an `agent` or a `run`. Format: [spec-rules.md](../../specs/spec-rules.md).

```toml
schema_version = 1

[rules.nightly-audit]
title = "Nightly dependency audit"
on = "schedule"
at = "03:00"
run = ["make", "audit"]
```

`check` validates it, and warns about a rule whose agent is inactive in the project. The file
turns nothing on: the operator enables each rule per environment
([orchestrator.md](orchestrator.md#rules)). Only the version on the base branch counts.

## The pre-push hook

`init`, `sync` and `upgrade` write the hook into `spillway-hooks/` inside the clone's common Git
directory (usually `.git/spillway-hooks/`) and set `core.hooksPath` to its absolute path. Every
linked worktree runs that same file, and checking out a branch does not change it. The committed
`.spillway/hooks/pre-push` is never executed.

- They leave Git alone, with a warning, if `core.hooksPath` points elsewhere or the clone
  already has its own hooks. A clone still set to `.spillway/hooks` by an earlier version is
  moved to the new folder: run `spillway-project sync` in each such clone. Nothing does it for
  you, and until then Git still runs the file of the work tree.
- On a clone that relies on Spillway's hook (`core.hooksPath` is `.spillway/hooks` or the
  installed folder), `sync` and `upgrade` fail (`hook_not_installed`, exit 4) when they cannot
  install it. The managed files are updated all the same. Remove the cause, then run `sync`.
  Where the project runs its own hooks, this stays a warning.
- There is one installed hook per clone. When a pushed commit holds a different
  `.spillway/hooks/pre-push`, the hook warns; run `spillway-project sync` from that branch.
- A pushed commit with no `.spillway/lock.toml` is not checked. The hook says so; CI remains the
  net.
- After moving a clone, `core.hooksPath` names a folder that is gone and Git runs no hook.
  `check` warns (`hooks_path_missing`) and `sync` repairs it.

What this gives up: other hooks a project put in `.spillway/hooks` (`pre-commit`,
`post-checkout`, ...) no longer run, and `sync` names them. A hook manager that reads versioned
files is not protected: what it runs still follows the checkout.

With your own hook manager, add one pre-push step, run from the project root:

```bash
spillway-project check --rev <commit>    # each commit being pushed
```

## CI

Download the release binary of the pinned version, compare its SHA-256 with the lock's entry
for the CI's target, then run `spillway-project check`. Both values come from the lock, never
from "latest". For a `x86_64` Linux job:

```bash
version=$(sed -n 's/^version = "\([0-9A-Za-z.-]*\)"$/\1/p' .spillway/lock.toml)
sum=$(sed -n 's/^"\{0,1\}x86_64-unknown-linux-gnu"\{0,1\} = "\([0-9a-f]\{64\}\)"$/\1/p' .spillway/lock.toml)
dir=$(mktemp -d)
curl --fail --location -o "$dir/spillway-project" \
  "https://github.com/julien-Lachaux/Spillway/releases/download/v$version/spillway-project" &&
  echo "$sum  $dir/spillway-project" | sha256sum --check --strict &&
  chmod +x "$dir/spillway-project" &&
  "$dir/spillway-project" check
```

## Upgrading

`upgrade --list` shows the published stable releases (the 100 latest), newest first, and marks
the pinned one. It needs the network and changes nothing.

`check` reports `lock_mismatch` when the lock does not list exactly the managed files of the
version it pins, or records one differently: run `sync` and review the diff.

`upgrade` refuses a downgrade (revert the upgrade commit instead), a modified or missing
managed file, and uncommitted changes to the lock, the managed files or the definition. It
prints what it added, changed and removed; review the diff and commit it.

It only removes files under `.claude/` and `.spillway/`.

The definitions of the agents were in `.claude/agents/spillway-<key>.md`. The first `upgrade` to a version
that has them in `.spillway/agents/` moves them, in the diff you review; your overlays and your own agents of
`.claude/agents/` stay. Until then, `spillway-env` reads them at their former place. Claude Code opened by
hand no longer offers Spillway's agents: they are for the sessions that Spillway starts.

Definition migrations: the framework is in place, but there is only one schema version, so
there is no migration step yet. An older definition is refused (`definition_outdated`), and a
rewritten definition would lose its comments.

## Releases and cache

Downloads come only from the GitHub releases of `julien-Lachaux/Spillway`, without
credentials. `HTTPS_PROXY` is honoured. The release's `checksums.txt` gives the SHA-256 per
target: the asset `spillway-project` is `x86_64-unknown-linux-gnu`, other targets are
`spillway-project-<target>` (`.exe` on Windows). A binary is checked before it can run, at
download and at every start from the cache.

### Signature

With a [release public key](releases.md) on the machine, a release is downloaded or started only
if `checksums.txt.minisig` signs its `checksums.txt` with that key, for that version.
The first of these files that exists is the key:

1. `/etc/spillway/release.pub` (Unix), put there by root;
2. your own: `$XDG_CONFIG_HOME/spillway/release.pub`, else
   `~/.config/spillway/release.pub`; `%APPDATA%\spillway\release.pub` on Windows.

Nothing in a project can name a key. With a key:

- a wrong signature, a release published without one (404), or a signed list that does not give
  the checksum the lock records, stops the command before the binary is downloaded (`release_signature_invalid`, exit 4); any other failure to download the
  signature is `network_error` (exit 4);
- a key file that cannot be used stops it too (`io_error`, exit 4): the next file is not tried.

With no key, the checksums are taken unsigned, as before, and the command says so on stderr
(not with `--quiet`).

`init`, `sync` and `upgrade` keep the signed list beside the binary in your cache, so that the
offline starts of the pinned version (`check`, the hook) verify it again. A binary cached
without it, or signed with a key that was since replaced, is not started: run
`spillway-project sync`, which fetches the signature. The system cache is not checked this way:
only root writes there, and root is who gives the key.

| Cache | Used on | Filled by |
| --- | --- | --- |
| `/var/cache/spillway/project/` | Runners (Unix). Looked up first. | Root. Not by this command yet. |
| `$XDG_CACHE_HOME/spillway/project/` or `~/.cache/...`; `%LOCALAPPDATA%` on Windows | Workstation | `init`, `sync`, `upgrade`, `fetch` |

The system cache must belong to root and be writable by root only, or it is refused.

Nothing is removed automatically. `prune` keeps the running version and the one the current
project pins; another project's version is downloaded again by its next `sync`.

## Exit status

| Exit | Meaning |
| --- | --- |
| 0 | Done, or everything matches. |
| 1 | The project has something to fix. |
| 2 | Usage error. |
| 3 | The files are newer than this binary can read. |
| 4 | The machine is at fault: missing or corrupt version, network, unreadable file, hook not installed. |
