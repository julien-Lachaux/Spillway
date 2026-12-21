# Spillway

A reusable multi-agent dev system, delivered as a Git submodule in each project.

- Reply to the operator in French; write code, comments, commit messages and docs in English.
- Conventional Commits, with a scope per area (e.g. `vps`).
- Decisions and open questions live in the claude.ai Project "Spillway" (`contexte.md`):
  do not contradict them; ask the operator if you cannot read them.

## Repository layout

- `Cargo.toml` + `crates/`: the Rust workspace (one repo, one workspace, one version;
  four binaries + the `spillway-common` library). `.github/`: Spillway's own CI.
- `docs/`: documentation of the software (how to use and run it).
- `specs/`: task specifications, one file per task (`spec-<topic>.md`), handed to the
  implementing model. Specs written before 2026-12-11 stay in the claude.ai Project.
- Nothing else at the root: no loose specs or notes.

## Areas

- [scripts/vps-dev-setup/](scripts/vps-dev-setup/): VPS setup and environment tooling.
  Self-contained, with its own rules in
  [scripts/vps-dev-setup/CLAUDE.md](scripts/vps-dev-setup/CLAUDE.md).
