# Spillway

A reusable multi-agent development system, written in Rust (four binaries: `spillway`,
`spillway-env`, `spillway-orchestrator`, `spillway-project`). Projects receive Spillway's
managed files through `spillway-project`, which pins the Spillway version per project in a
lock file; upgrading is an explicit command.

The Rust binaries do not exist yet: today the reference tooling is the Bash scripts below.

## Contents

- Rust workspace (`Cargo.toml`, `crates/`): one repository, one Cargo workspace, one
  version. Five crates: the four binaries `spillway`, `spillway-env`,
  `spillway-orchestrator`, `spillway-project`, and the shared library `spillway-common`
  (contract types between client, orchestrator and `spillway-env`). CI
  (`.github/workflows/ci.yml`) builds, tests and lints on every push, and publishes the
  four Linux binaries with their SHA-256 checksums on a version tag (`v*`).
- [scripts/vps-dev-setup/](scripts/vps-dev-setup/README.md): set up and run a remote
  development environment (Tailscale-only SSH, rootless Podman, Traefik with a wildcard
  certificate, one workspace per branch). Interim Bash tooling; the Rust `spillway-env` will
  replace the Bash `spillway-env` under the same name.
