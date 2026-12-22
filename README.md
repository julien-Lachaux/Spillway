# Spillway

A reusable multi-agent development system, written in Rust (five binaries: `spillway`,
`spillway-env`, `spillway-orchestrator`, `spillway-project`, `spillway-log`). Projects receive Spillway's
managed files through `spillway-project`, which pins the Spillway version per project in a
lock file; upgrading is an explicit command.

The Rust binaries are being written: today the reference tooling is the Bash scripts below.
The first read commands of the Rust `spillway-env` are described in
[docs/spillway-env.md](docs/spillway-env.md).
Adopting Spillway in a project: [docs/spillway-project.md](docs/spillway-project.md).
Installing and updating the binaries: [docs/install.md](docs/install.md).
Recording agent attempts: [docs/spillway-log.md](docs/spillway-log.md).
The model matrix: [docs/model-routing.md](docs/model-routing.md).

## Contents

- Rust workspace (`Cargo.toml`, `crates/`): one repository, one Cargo workspace, one
  version. Eight crates: the five binaries `spillway`, `spillway-env`,
  `spillway-orchestrator`, `spillway-project`, `spillway-log`, and the shared libraries
  `spillway-common` (contract types between client, orchestrator and `spillway-env`),
  `spillway-engine` (container engine abstraction) and `spillway-routing` (model matrix). CI
  (`.github/workflows/ci.yml`) builds, tests and lints on every push, and publishes the
  five Linux binaries with their SHA-256 checksums on a version tag (`v*`).
- [scripts/vps-dev-setup/](scripts/vps-dev-setup/README.md): set up and run a remote
  development environment (Tailscale-only SSH, rootless Podman, Traefik with a wildcard
  certificate, one workspace per branch). Interim Bash tooling; the Rust `spillway-env` will
  replace the Bash `spillway-env` under the same name.
