# scripts/vps-dev-setup: agent instructions

Bash tooling that sets up a Spillway remote dev environment (`vps-dev-1`) and runs one
*workspace* per branch on it (see [docs/glossary.md](../../docs/glossary.md)). Read
[README.md](README.md) first for what each script does and where it runs.

## Scope

- Self-contained: nothing here imports from, or is imported by, the rest of the repo.
  It stays in the socle for now (operator's decision, 2026-12-01), but the wider socle /
  per-project boundary is still open in `contexte.md`: do not move it or wire it into the
  rest of the socle without the operator's decision.
- Bash is the interim infra tooling (decision), independent of the socle's language, which is
  still open (TypeScript or Rust). The plan is to migrate `spillway-env` into the socle
  (`spillway env up/down/ls`) once that is decided. Until then these scripts and the
  `.spillway/env.sh` contract are the reference.
- These scripts run as **root** on a live machine. A wrong change can lock everyone out
  (sshd, nftables, pam). Never "fix" a script on the side of another task: report the bug,
  fix it in its own change, with a test or a verify step that covers it.

## Layout

- `vps/`: run as root on the VPS. `agent/`: run as `spillway-agent` on the VPS.
- `bin/`: installed as `/usr/local/bin/<name>` (no `.sh`). Each sources cleanly: `main` runs
  only when executed (`[[ "${BASH_SOURCE[0]}" == "$0" ]]`), so tests can source the helpers.
- `client/`: run on the operator's workstation (e.g. `spillway-agent-run`, the agent launcher
  with the read-only GitHub token). Same conventions as `bin/` (sourceable, `main` guard).
- `migrations/`: installed as `/usr/local/lib/spillway/migrations/` (no `.sh` change), applied
  by `spillway-migrate` (root only). One `NNNN-<name>.sh` per layout change, frozen once
  released.
- `runq/`: the run queue (`server/` on a runner, `client/` on its clients), installed per account
  under final names without `.sh`; whole programs, not sourceable. See `specs/spec-runq.md`.
- `verify/`: end-to-end checks, from the client except `verify-envs.sh` (on the VPS).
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
- Personal values (domain, operator name, IPs) only as overridable defaults
  (`VAR="${VAR:-default}"`) at the top of a script, never in docs or tests beyond examples.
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
Work on a branch inside its `spillway-env` worktree, never in a project's `repo/`
directly (see `skills/spillway-env/SKILL.md`).

## Who implements what (model rotation policy)

Claude **reviews**. Implementation tasks on this tooling go to the rotation models, per
`claude/politique-rotation-modeles.md`. The `spillway-log` tasks in
`claude/spec-spillway-log.md` are reserved for the rotation trial: do not implement them as
Claude.

Recorded bootstrap exceptions, where Claude did the work itself:
1. Planning the `spillway-log` tasks.
2. Writing `README.md` (task T5, tier C), during the first commits of the repo. T5 is
   therefore consumed; T1-T4 remain reserved for the rotation models.

## Reference docs (claude.ai Project "Spillway", ask the operator if you cannot read them)

- `contexte.md`: decisions taken and open questions. Do not contradict them.
- `claude/plan-setup-vps-dev.md`: phases, what each script does, lessons learned, security
  summary. Keep the README consistent with it.
- `claude/politique-rotation-modeles.md`: model rotation policy.
- `claude/spec-spillway-log.md`: next tool (`spillway-log`) and its tasks.
