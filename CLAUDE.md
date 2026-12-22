# Spillway

A reusable multi-agent dev system, written in Rust: five binaries (`spillway`, `spillway-env`,
`spillway-orchestrator`, `spillway-project`, `spillway-log`) from one repository, with one version.
Each project receives Spillway's managed files (method only: agent definitions and
instructions, hooks) through `spillway-project` (`init`, `sync`, `check`, `upgrade`), with the
Spillway version pinned in a lock file in the project. Updating it is an explicit step,
visible in review. The project keeps its own technology choices and can add an overlay to the
agents without editing the managed files.

- Reply to the operator in French; write code, comments, commit messages and docs in English.
- Conventional Commits, with a scope per area (e.g. `vps`).
- Decisions and open questions live in the claude.ai Project "Spillway" (`contexte.md`):
  do not contradict them; ask the operator if you cannot read them.

## Repository layout

- `Cargo.toml` + `crates/`: the Rust workspace (one repo, one workspace, one version;
  five binaries + the `spillway-common` and `spillway-engine` libraries). `.github/`: Spillway's own CI.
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
