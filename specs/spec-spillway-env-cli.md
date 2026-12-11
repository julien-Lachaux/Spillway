# Task 3: `spillway-env`, the environment CLI, with `space` subcommands

Area: `scripts/vps-dev-setup/`. Scope `vps`. Implementation by a rotation model, review by Claude
(see the area's `CLAUDE.md`), unless the operator grants an exception. Tier: to be assigned by the
operator. Status: **proposed**, to confirm with the operator before implementation.

Depends on task 1 (`spec-spillway-migrations.md`: layout version, `spillway-migrate`) and comes
after task 2 (`spec-spillway-layout.md`, migration 0002). This task ships migration 0003. If the
operator prefers to ship it before tasks 1 and 2, the migration becomes a one-off script run by
hand and tasks 1 and 2 are updated to the new names.

## Why

Operator's decisions (2026-12-11):

- Vocabulary: an **environment** is the machine; it hosts **projects**; a project has **spaces**
  (one per branch or ticket: worktree, running app, HTTPS URL). See `docs/glossary.md`.
- `spillway-env` becomes the CLI **of the environment**: `spillway-env setup` sets the environment
  up, `spillway-env space ...` manages its spaces, and the environment has a name readable with
  `spillway-env name` (e.g. `dev-server-1`).
- Every identifier is renamed now, even if it breaks the current machine: the operator migrates it.
- The Rust binary `spillway-host` is renamed **`spillway-env`**: it will replace this Bash CLI under
  the same name and the same commands. This task renames the Bash tool first.

Today `spillway-env` manages per-branch "environments" (now spaces), and the hook contract, the
containers, the state and the limit all say `env` for a space.

## Naming

| Today | After |
|---|---|
| `spillway-env up <repo> <branch> [--base <ref>]` | `spillway-env space up <repo> <branch> [--base <ref>]` |
| `spillway-env down <slug>` | `spillway-env space down <slug>` |
| `spillway-env ls [--json]` | `spillway-env space ls [--json]` |
| `spillway-env stats <slug>` | `spillway-env space stats <slug>` |
| (none) | `spillway-env name`: prints the environment name |
| (none) | `spillway-env info [--json]`: name, domain, `MAX_SPACES`, spaces in use, layout version |
| (none) | `spillway-env setup`: see "Setup" below |
| hook `.spillway/env.sh up\|down` | `.spillway/space.sh up\|down` |
| `SPILLWAY_ENV_SLUG` | `SPILLWAY_SPACE_SLUG` |
| `SPILLWAY_ENV_NAME` (`env-<slug>`) | `SPILLWAY_SPACE_NAME` (`space-<slug>`) |
| `SPILLWAY_ENV_HOST` | `SPILLWAY_SPACE_HOST` (the HTTP host name of the space) |
| `SPILLWAY_ENV_URL` | `SPILLWAY_SPACE_URL` |
| (none) | `SPILLWAY_ENV_NAME`: the environment name, also passed to the hook |
| `SPILLWAY_ENV_WAIT` | `SPILLWAY_SPACE_WAIT` |
| containers, volumes, networks `env-<slug>-...` | `space-<slug>-...` |
| web alias `env-<slug>-web`, Traefik router/service `env-<slug>` | `space-<slug>-web`, `space-<slug>` |
| route files `routes/env-<slug>.yml` | `routes/space-<slug>.yml` |
| state `~/.local/state/spillway/envs/<slug>.env` | `~/.local/state/spillway/spaces/<slug>.space` |
| `MAX_ENVS` in `/etc/spillway/environment.conf` | `MAX_SPACES` (same file) |
| (none) | `ENV_NAME` in `/etc/spillway/environment.conf` |
| `verify/verify-envs.sh` | `verify/verify-spaces.sh` |
| `tests/spillway-env.bats` | kept, cases renamed |
| skill `skills/spillway-env/` | `skills/spillway-space/` (it teaches the space workflow) |

Kept: the command name `spillway-env`, `/etc/spillway/environment.conf` (it is the machine's file,
which now matches its name), the Tailscale tag `tag:spillway-env` (it tags the machine),
`SPILLWAY_EDGE_NETWORK`, `DEV_DOMAIN`.

**Slug length.** `space-` is two characters longer than `env-`. The alias `space-<slug>-web` must
fit a 63-character DNS label: slug at most 53. Today's `SLUG_MAX=40` is unaffected; the
Rust `spillway-env` contract already uses 53.

**No compatibility layer.** No alias for the old subcommands, no fallback on `MAX_ENVS` or
`.spillway/env.sh` (operator's decision: break and migrate). The old forms fail with a message that
names the new one (`'spillway-env up' is now 'spillway-env space up'`), exit 2.

## Environment name

- `ENV_NAME=<name>` in `/etc/spillway/environment.conf` (root-owned, 644 once the known issue on
  mode 700 is fixed). Same character rules as a DNS label. Missing: `spillway-env name` fails with
  "not configured" (exit 1); `space up` still works and passes an empty `SPILLWAY_ENV_NAME`.
- `vps/bootstrap.sh` gets an `ENV_NAME` variable with no default (like `DEV_DOMAIN`): it refuses
  to run without it and writes it to the file.
- The name is an operator value: never hard-coded, examples use `dev-server-1`.

## Setup

`spillway-env setup` runs as the agent user (like the rest of `spillway-env`) and runs the
agent-side setup in order, idempotently: `traefik-setup` then `git-identity-setup`, with the same
variables as today. The root-side setup (`vps/bootstrap.sh`, `vps/podman-setup.sh`) stays as root
scripts: `spillway-env` refuses root and must not gain a root mode. Installing the agent setup
scripts next to `spillway-env` (in `/usr/local/lib/spillway/setup/`) is part of this task.
`setup --check` runs the matching `verify/` checks that work on the machine itself.

Open point for the operator: whether the root side should also become a command (for example
`spillway-env setup --system`, refused unless root, only valid on that path). Proposed: no, keep
root and agent tools separate.

## Changes

- `bin/spillway-env.sh`: subcommand dispatch (`name`, `info`, `setup`, `space <verb>`), renames
  above, usage text and messages say "space" for a space and "environment" for the machine.
  Pure helpers renamed (`max_envs` → `max_spaces`, `env_count` → `space_count`, `env_status` →
  `space_status`), with their tests.
- `verify/verify-envs.sh` → `verify/verify-spaces.sh`, demo project hook renamed.
- `vps/bootstrap.sh`: `ENV_NAME`, `MAX_SPACES`.
- `skills/spillway-env/` → `skills/spillway-space/`, rewritten for the new commands.
- `README.md`, `CLAUDE.md` of the area, root `README.md`, `docs/glossary.md` (remove the
  "legacy names" notes), `specs/spec-spillway-layout.md` and `specs/spec-spillway-migrations.md`
  (command names), and the operator's account skill (copy of the area skill).

## Migration `migrations/0003-spaces.sh`

`# run-as: agent`, frozen, idempotent, with `plan`/`check`/`apply` (task 1 contract). Root-side
part (`MAX_ENVS` → `MAX_SPACES`, add `ENV_NAME`) in `migrations/0003-spaces-root.sh`, `# run-as:
root`, or in the same migration if task 1 allows one migration to have both parts (to settle in
task 1).

1. `check`: refuses while a project of a live space has no `.spillway/space.sh` (the operator
   renames the hook in each project repo first: it is project code, the migration never commits
   in a project).
2. For each live space (state file present): run the **old** hook `down` with the old variables
   (containers `env-<slug>-...` removed, volumes included: databases are disposable), remove
   `routes/env-<slug>.yml`.
3. Move `envs/<slug>.env` to `spaces/<slug>.space`.
4. Run the **new** hook `up` from the same worktree with the new variables, write
   `routes/space-<slug>.yml`.
5. Root part: rename `MAX_ENVS` to `MAX_SPACES` in `environment.conf`, add `ENV_NAME` if
   missing (value asked by `spillway-migrate`, never guessed).
6. Remove `~/.claude/skills/spillway-env`, install `~/.claude/skills/spillway-space`.

Worktrees and branches are not touched.

## Tests

- `tests/spillway-env.bats`: dispatch (`space up` works, old `up` fails with exit 2 and the new
  name), `name` with and without `ENV_NAME`, `info --json`, `max_spaces` parser, slug at 53,
  hook receives `SPILLWAY_SPACE_*` and `SPILLWAY_ENV_NAME`, route file and container prefix
  `space-`.
- `tests/migration-0003.bats` on a throwaway `HOME` with a fixture of the old names and a stub
  hook: `plan` changes nothing; `apply` result; second `apply` is a no-op; `check` refuses when a
  project has no `.spillway/space.sh`.
- `shellcheck -S warning scripts/vps-dev-setup/*/*.sh` and `bats scripts/vps-dev-setup/tests/`
  pass.

## Security

- `ENV_NAME` and `MAX_SPACES` stay in the root-owned file: agents can read, not change them.
- The migration runs project hooks: same trust rule as `space up` (trusted repos only).
- `spillway-env` keeps refusing root; `setup` never escalates.
- No personal value in the repo: examples use `dev-server-1` and `dev.example.com`.

## Accessibility (CLI output)

- Messages name the new command when an old one is used; errors go to stderr with a stable exit
  code (2 usage, 1 failure, 3 layout version from task 1).
- `info` and `space ls` keep a plain-text table readable without colour, and `--json` for tools.

## Done when

- On the machine, after update and migration: `spillway-env name` prints the environment name,
  `spillway-env space ls` lists every space, each space URL answers, `verify-spaces.sh` passes,
  no container, route or state file is left with the `env-` prefix.
- `grep -rnE 'SPILLWAY_ENV_(SLUG|HOST|URL|WAIT)|MAX_ENVS|env-\$|\.spillway/env\.sh'
  scripts/ docs/ specs/` returns only the frozen migration 0003 and its test.

## Out of scope

- The Rust `spillway-env` (contract in the claude.ai Project, `claude/spec-spillway-env.md`). Its
  command names, hook contract and settings file are already aligned with this task.
- Renaming the area folder `scripts/vps-dev-setup/`.
