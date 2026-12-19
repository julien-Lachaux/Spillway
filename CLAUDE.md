# Spillway

A reusable multi-agent dev system, delivered as a Git submodule in each project.

- Reply to the operator in French; write code, comments, commit messages and docs in English.
- Conventional Commits, with a scope per area (e.g. `vps`).
- Decisions and open questions live in the claude.ai Project "Spillway" (`contexte.md`):
  do not contradict them; ask the operator if you cannot read them.

## Repository layout

- `docs/`: documentation of the software (how to use and run it).
- `specs/`: task specifications, one file per task (`spec-<topic>.md`), handed to the
  implementing model. Specs written before 2026-12-11 stay in the claude.ai Project.
- Nothing else at the root: no loose specs or notes.

## Vocabulary

An **environment** is a machine (remote server or workstation); it hosts **projects**; a
project has **workspaces** (`workspace` in code), one per branch or ticket: worktree, running app and
HTTPS URL. Never say "host" for the machine. See [docs/glossary.md](docs/glossary.md).

## Areas

- [scripts/vps-dev-setup/](scripts/vps-dev-setup/): Environment setup and workspace tooling (one workspace per branch).
  Self-contained, with its own rules in
  [scripts/vps-dev-setup/CLAUDE.md](scripts/vps-dev-setup/CLAUDE.md).
