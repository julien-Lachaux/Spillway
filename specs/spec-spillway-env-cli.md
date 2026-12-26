# Task 3: `spillway-env`, the environment CLI, with `workspace` subcommands

Area: `scripts/vps-dev-setup/`. Scope `vps`. Spillway is developed with Anthropic models since
2026-12-19 (see the area's `CLAUDE.md`). Status: **implemented** (2026-12-22), migration 0003 to be
run by the operator on each machine.

Setting names are those in force since migration 0004 (2026-12-22: every setting is named
`SPILLWAY_<NAME>`). The naming table and the migration section below keep the names of migration
0003, which is frozen: `ENV_NAME`, `DEV_DOMAIN`, `MAX_WORKSPACES`...

Depends on task 1 (`spec-spillway-migrations.md`: layout version, `spillway-migrate`) and comes
after task 2 (`spec-spillway-layout.md`, migration 0002). This task ships migration 0003. If the
operator prefers to ship it before tasks 1 and 2, the migration becomes a one-off script run by
hand and tasks 1 and 2 are updated to the new names.

## Why

Operator's decisions (2026-12-11):

- Vocabulary: an **environment** is the machine; it hosts **projects**; a project has **workspaces**
  (one per branch or ticket: worktree, running app, HTTPS URL). See `docs/en/glossary.md`.
- `spillway-env` becomes the CLI **of the environment**: `spillway-env setup` sets the environment
  up, `spillway-env workspace ...` manages its workspaces, and the environment has a name readable with
  `spillway-env name` (e.g. `dev-server-1`).
- Every identifier is renamed now, even if it breaks the current machine: the operator migrates it.
- The Rust binary `spillway-host` is renamed **`spillway-env`**: it will replace this Bash CLI under
  the same name and the same commands. This task renames the Bash tool first.

Today `spillway-env` manages per-branch "environments" (now workspaces), and the hook contract, the
containers, the state and the limit all say `env` for a workspace.

## Naming

| Today | After |
|---|---|
| `spillway-env up <repo> <branch> [--base <ref>]` | `spillway-env workspace up <repo> <branch> [--base <ref>]` |
| `spillway-env down <slug>` | `spillway-env workspace down <slug>` |
| `spillway-env ls [--json]` | `spillway-env workspace ls [--json]` |
| `spillway-env stats <slug>` | `spillway-env workspace stats <slug>` |
| (none) | `spillway-env name`: prints the environment name |
| (none) | `spillway-env info [--json]`: name, domain, `SPILLWAY_MAX_WORKSPACES`, workspaces in use, layout version |
| (none) | `spillway-env setup`: see "Setup" below |
| hook `.spillway/env.sh up\|down` | `.spillway/workspace.sh up\|down` |
| `SPILLWAY_ENV_SLUG` | `SPILLWAY_WORKSPACE_SLUG` |
| `SPILLWAY_ENV_NAME` (`env-<slug>`) | `SPILLWAY_WORKSPACE_NAME` (`ws-<slug>`) |
| `SPILLWAY_ENV_HOST` | `SPILLWAY_WORKSPACE_HOST` (the HTTP host name of the workspace) |
| `SPILLWAY_ENV_URL` | `SPILLWAY_WORKSPACE_URL` |
| (none) | `SPILLWAY_ENV_NAME`: the environment name, also passed to the hook |
| `SPILLWAY_ENV_WAIT` | `SPILLWAY_WORKSPACE_WAIT` |
| containers, volumes, networks `env-<slug>-...` | `ws-<slug>-...` |
| web alias `env-<slug>-web`, Traefik router/service `env-<slug>` | `ws-<slug>-web`, `ws-<slug>` |
| route files `routes/env-<slug>.yml` | `routes/ws-<slug>.yml` |
| state `~/.local/state/spillway/envs/<slug>.env` | `~/.local/state/spillway/workspaces/<slug>.workspace` |
| `MAX_ENVS` in `/etc/spillway/environment.conf` | `MAX_WORKSPACES` (same file) |
| (none) | `ENV_NAME` in `/etc/spillway/environment.conf` |
| `verify/verify-envs.sh` | `verify/verify-workspaces.sh` |
| `tests/spillway-env.bats` | kept, cases renamed |
| skill `skills/spillway-env/` | `skills/spillway-workspace/` (it teaches the workspace workflow) |

Kept: the command name `spillway-env`, `/etc/spillway/environment.conf` (it is the machine's file,
which now matches its name), the Tailscale tag `tag:spillway-env` (it tags the machine),
`SPILLWAY_EDGE_NETWORK`, `SPILLWAY_DEV_DOMAIN`.

**Slug length.** Container, volume, network, alias, router and route names use the short
prefix `ws-` (operator's decision, 2026-12-19), one character shorter than `env-`. The alias
`ws-<slug>-web` must fit a 63-character DNS label: slug at most 53, as in the Rust
`spillway-env` contract. Today's `SLUG_MAX=40` is unaffected.

**What belongs to a workspace** (2026-12-22). `workspace down`, `ls`, `stats` and the posture check
use one helper (`workspace_objects`), with the rule of `spec-container-engine.md` section 7.1: the
label `io.spillway.workspace` decides when present; otherwise the name is `ws-<slug>` or starts with
`ws-<slug>-` or `ws-<slug>_`, and matches no longer known slug (`ws-demo-2-web` is never part of
`demo`). Migration 0003 carries its own copy for the `env-` names. `down` works without the project
hook (warning on stderr); if something cannot be removed it reports it, keeps the state and the
worktree, and exits 1, so that it can be run again.

**No compatibility layer.** No alias for the old subcommands, no fallback on `MAX_ENVS` or
`.spillway/env.sh` (operator's decision: break and migrate). The old forms fail with a message that
names the new one (`'spillway-env up' is now 'spillway-env workspace up'`), exit 2.

## Environment name

- `SPILLWAY_ENV_NAME=<name>` in `/etc/spillway/environment.conf` (root-owned, 644: see "Machine settings
  file"). Same character rules as a DNS label. Missing: `spillway-env name` fails with
  "not configured" (exit 1); `workspace up` still works and passes an empty `SPILLWAY_ENV_NAME`.
- `vps/bootstrap.sh` gets an `SPILLWAY_ENV_NAME` variable with no default (like `SPILLWAY_DEV_DOMAIN`): it refuses
  to run without it and writes it to the file.
- The name is an operator value: never hard-coded, examples use `dev-server-1`.

## Machine settings file

Operator's decision (2026-12-18): this task also carries the former separate tasks "fix the
permissions of `/etc/spillway` and create `environment.conf`" and "phase 7: declare the server as
a Spillway environment", so that one task owns `/etc/spillway/environment.conf`.

- **Permissions.** `vps/bootstrap.sh` makes `/etc/spillway` `755 root:root` (converging on an
  existing mode-700 directory) and `environment.conf` `644 root:root`. The root password marker
  (`root-password-rotated`) stays `600 root:root`, enforced outside its creation block so existing
  machines converge. The header line "no forwarding" is corrected (local forwarding to the machine
  itself only, no remote, agent or X11 forwarding).
- **Creation.** `bootstrap.sh` creates `environment.conf` only when it is missing, directly with
  mode 644 (no window with looser modes), and never rewrites an existing file: the operator edits
  it by hand, and the migration handles existing files. Content: a short comment (what the file
  is, that `spillway-env` reads it, root-owned so agents cannot raise their own limits, edit as
  root), then `SPILLWAY_ENV_NAME`, `SPILLWAY_DEV_DOMAIN`, `SPILLWAY_OPERATOR`, `SPILLWAY_MAX_WORKSPACES`, and, without Bash behaviour
  attached (the Rust binary will use them), `SPILLWAY_MAX_WORKSPACES_CEILING` (4, never below
  `SPILLWAY_MAX_WORKSPACES`), `SPILLWAY_AUTO_UPDATE` (`patch`), `SPILLWAY_MAX_RUNS` (1) and `SPILLWAY_MAX_RUNS_CEILING` (4).
  `bootstrap.sh` takes
  `SPILLWAY_ENV_NAME`, `SPILLWAY_DEV_DOMAIN` and `SPILLWAY_OPERATOR` with no default and refuses to run without
  them; `SPILLWAY_MAX_WORKSPACES` defaults to 4, validated as a positive integer, and must match
  `DEFAULT_MAX_WORKSPACES` in `bin/spillway-env.sh` (comment on both lines).
- **Reading.** `spillway-env` and `spillway-git-identity` read `SPILLWAY_DEV_DOMAIN` and
  `SPILLWAY_OPERATOR` from the file. A variable exported in the environment still overrides the
  file (tests, transition); with neither, they fail as today. The migration removes the exports
  from the agent's `.bashrc` once the file holds the values.
- **Unreadable file.** `max_workspaces` warns on stderr (existing `log` helper, file named, default
  used) when the file cannot be read and either it exists or its parent directory exists but is
  not searchable; stdout carries only the number. A file genuinely missing: default, no warning.
- **Checks.** `verify/verify-access.sh`, section "Privileges": `/etc/spillway` searchable and not
  writable by the agent; `environment.conf` exists, readable, not writable, with
  `^SPILLWAY_MAX_WORKSPACES=[0-9]+$` and `^SPILLWAY_ENV_NAME=`. `README.md` of the area, section "Limits": remove the
  "known issue" on mode 700, state the modes and that a re-run keeps the file.
- **Tests.** In `tests/spillway-env.bats`, with `run --separate-stderr`, skipped as root: file mode
  `000` and directory mode `000` both give the default on stdout and the warning on stderr (the
  directory mode is restored in `teardown`); a file in a missing directory gives no warning.
  `bootstrap.sh` stays idempotent: a second run leaves an existing `environment.conf`
  byte-for-byte unchanged (`sha256sum` before and after, shown on temp paths as non-root).

## Setup

`spillway-env setup` runs as the agent user (like the rest of `spillway-env`) and runs the
agent-side setup in order, idempotently: `traefik-setup` then `git-identity-setup`, with the same
variables as today. The root-side setup (`vps/bootstrap.sh`, `vps/podman-setup.sh`) stays as root
scripts: `spillway-env` refuses root and must not gain a root mode. Installing the agent setup
scripts next to `spillway-env` (in `/usr/local/lib/spillway/setup/`) is part of this task.
`setup --check` runs the matching `verify/` checks that work on the machine itself.

Decided: the root side does not become a command; root and agent tools stay separate.

## Changes

- `bin/spillway-env.sh`: subcommand dispatch (`name`, `info`, `setup`, `workspace <verb>`), renames
  above, usage text and messages say "workspace" for a workspace and "environment" for the machine.
  Pure helpers renamed (`max_envs` → `max_workspaces`, `env_count` → `workspace_count`, `env_status` →
  `workspace_status`), with their tests.
- `verify/verify-envs.sh` → `verify/verify-workspaces.sh`, demo project hook renamed.
- `vps/bootstrap.sh`: `ENV_NAME`, `MAX_WORKSPACES`, and the settings file (section above).
- `skills/spillway-env/` → `skills/spillway-workspace/`, rewritten for the new commands.
- `README.md`, `CLAUDE.md` of the area, root `README.md`, `docs/en/glossary.md` (remove the
  "legacy names" notes), `specs/spec-spillway-layout.md` and `specs/spec-spillway-migrations.md`
  (command names), and the operator's account skill (copy of the area skill).

## Migration `migrations/0003-workspaces.sh`

`# run-as: root`, frozen, idempotent, with `plan`/`check`/`apply` (task 1 contract). One file holds
both parts, because `spillway-migrate` records the version after each file: the root part edits
`/etc/spillway` first, then the file starts itself again as the agent (`runuser`, clean
environment) for everything in the agent's home.

1. `check`: refuses while a project of a live workspace has no `.spillway/workspace.sh` (the operator
   renames the hook in each project repo first: it is project code, the migration never commits
   in a project).
2. For each live workspace (state file present): run the **old** hook `down` with the old variables
   (or the renamed hook, with the old names, when only that one is left; containers
   `env-<slug>-...` removed, volumes included: databases are disposable), remove
   `routes/env-<slug>.yml`.
3. Move `envs/<slug>.env` to `workspaces/<slug>.workspace`.
4. Run the **new** hook `up` from the same worktree with the new variables, write
   `routes/ws-<slug>.yml`.
5. Root part (runs first): fix the modes of `/etc/spillway` and `environment.conf`, rename `MAX_ENVS` to
   `MAX_WORKSPACES`, add `ENV_NAME`, `DEV_DOMAIN` and `SPILLWAY_OPERATOR` if missing (values asked on
   the terminal during `apply`, never guessed), then remove the `DEV_DOMAIN` and `SPILLWAY_OPERATOR`
   exports from the agent's `.bashrc`.
6. Remove `~/.claude/skills/spillway-env` once `~/.claude/skills/spillway-workspace` is there
   (`spillway-update` installs it before the migration).

Worktrees and branches are not touched.

## Tests

- `tests/spillway-env.bats`: dispatch (`workspace up` works, old `up` fails with exit 2 and the new
  name), `name` with and without `SPILLWAY_ENV_NAME`, `info --json`, `max_workspaces` parser, slug at 53,
  hook receives `SPILLWAY_WORKSPACE_*` and `SPILLWAY_ENV_NAME`, route file and container prefix
  `ws-`.
- `tests/migration-0003.bats` on a throwaway `HOME` with a fixture of the old names and a stub
  hook: `plan` changes nothing; `apply` result; second `apply` is a no-op; `check` refuses when a
  project has no `.spillway/workspace.sh`.
- `shellcheck -S warning scripts/vps-dev-setup/*/*.sh` and `bats scripts/vps-dev-setup/tests/`
  pass.

## Security

- `SPILLWAY_ENV_NAME`, `SPILLWAY_DEV_DOMAIN`, `SPILLWAY_OPERATOR` and `SPILLWAY_MAX_WORKSPACES` stay in the root-owned file:
  agents can read, not change them. The file holds no secret: it is world-readable by design.
- The migration runs project hooks: same trust rule as `workspace up` (trusted repos only).
- `spillway-env` keeps refusing root; `setup` never escalates.
- No personal value in the repo: examples use `dev-server-1` and `dev.example.com`.

## Accessibility (CLI output)

- Messages name the new command when an old one is used; errors go to stderr with a stable exit
  code (2 usage, 1 failure, 3 layout version from task 1).
- `info` and `workspace ls` keep a plain-text table readable without colour, and `--json` for tools.

## Done when

- On the machine, after update and migration: `spillway-env name` prints the environment name,
  `spillway-env workspace ls` lists every workspace, each workspace URL answers, `verify-workspaces.sh` passes,
  no container, route or state file is left with the `env-` prefix.
- `grep -rnE 'SPILLWAY_ENV_(SLUG|HOST|URL|WAIT)|MAX_ENVS|env-\$|\.spillway/env\.sh'
  scripts/ docs/ specs/` returns only the frozen migrations 0002 and 0003, their tests, the refusal test in
  `tests/spillway-env.bats`, and this spec.

## Out of scope

- The Rust `spillway-env` (contract in the claude.ai Project, `claude/spec-spillway-env.md`). Its
  command names, hook contract and settings file are already aligned with this task.
- Renaming the area folder `scripts/vps-dev-setup/`.
