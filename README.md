# Spillway

A reusable multi-agent development system, meant to be included as a Git submodule in each
project.

## Contents

- Rust workspace (`Cargo.toml`, `crates/`): one repository, one Cargo workspace, one
  version. Five crates: the four binaries `spillway`, `spillway-env`,
  `spillway-orchestrator`, `spillway-project`, and the shared library `spillway-common`
  (contract types between client, orchestrator and `spillway-env`). CI
  (`.github/workflows/ci.yml`) builds, tests and lints on every push, and publishes the
  four Linux binaries with their SHA-256 checksums on a version tag (`v*`).
- [scripts/vps-dev-setup/](scripts/vps-dev-setup/README.md): set up and run a remote dev
  VPS (Tailscale-only SSH, rootless Podman, Traefik with a wildcard certificate, one
  environment per branch). Interim Bash tooling; the Rust `spillway-env` will replace the
  Bash `spillway-env` under the same name.
