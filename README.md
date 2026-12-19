# Spillway

A reusable multi-agent development system, written in Rust (four binaries: `spillway`,
`spillway-env`, `spillway-orchestrator`, `spillway-project`). Projects receive Spillway's
managed files through `spillway-project`, which pins the Spillway version per project in a
lock file; upgrading is an explicit command.

The Rust binaries do not exist yet: today the reference tooling is the Bash scripts below.

## Contents

- [scripts/vps-dev-setup/](scripts/vps-dev-setup/README.md): set up and run a remote
  development environment (Tailscale-only SSH, rootless Podman, Traefik with a wildcard certificate, one
  workspace per branch).
