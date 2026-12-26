# scripts/vps-dev-setup: agent instructions

Bash tooling that sets up a Spillway remote dev environment and runs one
*workspace* per branch on it (see [docs/en/glossary.md](../../docs/en/glossary.md)). Read
[README.md](README.md) first for what each script does and where it runs.

## Scope

- Self-contained: nothing here imports from, or is imported by, the rest of the repo.
  It stays in the socle for now (operator's decision, 2026-12-01), but the wider socle /
  per-project boundary is still open in `contexte.md`: do not move it or wire it into the
  rest of the socle without the operator's decision.
- Bash is the interim infra tooling (decision), independent of the socle's language, which is
  still open (TypeScript or Rust). The plan is to migrate `spillway-env` into the socle
  once that is decided. Until then these scripts and the `.spillway/workspace.sh` contract are
  the reference.
- These scripts run as **root** on a live machine. A wrong change can lock everyone out
  (sshd, nftables, pam). Never "fix" a script on the side of another task: report the bug,
  fix it in its own change, with a test or a verify step that covers it.

## Layout

- `vps/`: run as root on the VPS. `agent/`: run as `spillway-agent` on the VPS,
  through `spillway-env setup` (installed in `/usr/local/lib/spillway/setup/`).
- `bin/`: installed as `/usr/local/bin/<name>` (no `.sh`). Each sources cleanly: `main` runs
  only when executed (`[[ "${BASH_SOURCE[0]}" == "$0" ]]`), so tests can source the helpers.
  `spillway-settings.sh` is the one shared library: every tool sources it to read its settings,
  except `spillway-migrate`, `spillway-update` and the migrations, which stay self-contained.
- `client/`: run on the operator's workstation (e.g. `spillway-agent-run`, the agent launcher
  with the read-only GitHub token). Same conventions as `bin/` (sourceable, `main` guard).
- `migrations/`: installed as `/usr/local/lib/spillway/migrations/` (no `.sh` change), applied
  by `spillway-migrate` (root only). One `NNNN-<name>.sh` per layout change, frozen once
  released.
- `runq/`: the run queue, under final names without `.sh`. `server/` on a runner, root-owned in
  `/usr/local/lib/spillway/runq/`; `client/` on its clients, installed per account; whole programs, not sourceable. See `specs/spec-runq.md`.
- `verify/`: end-to-end checks, from the client except `verify-workspaces.sh` (on the VPS).
- `tests/`: bats. `skills/`: agent skills copied to `~/.claude/skills/` on the VPS.

## Conventions

- Bash only, `#!/usr/bin/env bash`, `set -euo pipefail` (verify scripts use `set -uo
  pipefail` and count failures instead of exiting on the first).
- `shellcheck -S warning` clean, no blanket disables. Info-level notes (e.g. SC2016 on
  single-quoted commands meant to expand on the VPS) are accepted.
- Every script is **idempotent**: re-running converges, never duplicates config lines.
- Root scripts force `PATH` at the top. A plain `su` keeps the agent's `PATH`, which would
  let agent-writable directories shadow system binaries.
- Every pure function and every lifecycle (`up`/`down`, setup end-to-end on a throwaway
  `HOME`) has a bats test. Keep pure helpers in a "Pure helpers" section.
- Any change to where things live on the machine ships with a migration in `migrations/`
  and a bump of `LAYOUT_VERSION` in the guarded `bin/` scripts, in the same change (a
  bats test enforces the consistency). A migration, once released, is never edited: fix
  forward with a new one.
- No symlinks in the layout, except for a precise need explained in a comment next to the
  `ln`.
- Settings of a machine (`SPILLWAY_ENV_NAME`, `SPILLWAY_DEV_DOMAIN`, `SPILLWAY_OPERATOR`, limits) are read from
  the root-owned `/etc/spillway/environment.conf`, parsed and never sourced.
- Every setting read from a file or from the environment is named `SPILLWAY_<NAME>` (operator's
  decision, 2026-12-22), tests included; standard variables (`GIT_*`, `XDG_*`, `GH_TOKEN`...) and a
  project's own variables keep their names. The former names go through `adopt_former` and
  `conf_get` (`bin/spillway-settings.sh`), never through a fallback written in a script.
- No personal value (domain, operator name, machine name, IPs, DNS servers of a zone) in the repo,
  defaults included: such a setting is required (`VAR="${VAR:?set VAR to ..., e.g. ...}"`), and docs
  and tests use generic examples.
- No secrets in the repo: no private keys, no OVH keys, no Tailscale auth keys, no `.pub`
  of the agent key unless the operator asks.
- English for code, comments, commit messages and docs. Conventional Commits, scope `vps`
  (`feat(vps): ...`, `fix(vps): ...`, `docs(vps): ...`).

## Running checks

From the repo root:

```bash
shellcheck -S warning scripts/vps-dev-setup/*/*.sh
bats scripts/vps-dev-setup/tests/
```

Also, from this folder: `shellcheck -S warning runq/*/* tests/runq-fake-ssh`.

The bats suite needs `git` and `python3` with PyYAML. It never touches Podman, the network or
the real `HOME`. Machine-level checks are the `verify/` scripts and need the real VPS.

## Commits made on the VPS

Before any commit on the VPS, declare who you are with your exact model and version:

```bash
eval "$(spillway-git-identity <provider/model@version>)"
```

Git refuses the commit otherwise. Never use `--human`: it is reserved for the operator.
Work on a branch inside its workspace's worktree, never in a project's `repo/`
directly (see `skills/spillway-workspace/SKILL.md`).

## Who implements what

Spillway is developed with Anthropic models since 2026-12-19: they implement and review. The
former rotation policy (`claude/politique-rotation-modeles.md`) no longer applies, and the
`spillway-log` tasks are no longer reserved for the rotation trial: implement them like any
other task (see `specs/spec-model-routing.md`).

Recorded exceptions from the rotation period, where Claude did the work itself:
1. Planning the `spillway-log` tasks.
2. Writing `README.md` (task T5, tier C), during the first commits of the repo. T5 is
   therefore consumed.

## Reference docs (claude.ai Project "Spillway", ask the operator if you cannot read them)

- `contexte.md`: decisions taken and open questions. Do not contradict them.
- `claude/plan-setup-vps-dev.md`: phases, what each script does, lessons learned, security
  summary. Keep the README consistent with it.
- `claude/politique-rotation-modeles.md`: former model rotation policy (history).
- `claude/spec-spillway-log.md`: `spillway-log` journal and its tasks.
