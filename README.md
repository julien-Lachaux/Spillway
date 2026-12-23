# Spillway

A reusable multi-agent development system, written in Rust (five binaries: `spillway`,
`spillway-env`, `spillway-orchestrator`, `spillway-project`, `spillway-log`). Projects receive Spillway's
managed files through `spillway-project`, which pins the Spillway version per project in a
lock file; upgrading is an explicit command.

The Rust binaries are being written. Until they are delivered, the reference tooling of an
environment is the Bash scripts of [scripts/vps-dev-setup/](scripts/vps-dev-setup/README.md).

| Binary | Where it runs | What works today |
| --- | --- | --- |
| `spillway` | the operator's workstation | `env`, `workspace`, `github`, `project`, `routing`; `orchestrator` is not implemented |
| `spillway-env` | every environment | workspaces, worktrees, routes, repositories, identity, metrics, requests, `install` and `self-update`; `run` is not implemented |
| `spillway-orchestrator` | environments with that role | `routing pick` only |
| `spillway-project` | workstation, runners, CI | `init`, `sync`, `check`, `upgrade`, `prune`, `brief` |
| `spillway-log` | every environment | the attempt journal |

`--help` on each lists its commands.

## Documentation

| Guide | About |
| --- | --- |
| [Installing and updating](docs/install.md) | the binaries of an environment |
| [`spillway-env`](docs/spillway-env.md) | command line, RPC, settings, update service |
| [Environments and workspaces](docs/environments.md) | `spillway env` and `spillway workspace` |
| [Desktop application](docs/desktop.md) | building and running the interface |
| [Creating and deploying a project](docs/projects.md) | `spillway github` and `spillway project` |
| [`spillway-project`](docs/spillway-project.md) | adopting Spillway in a project |
| [`spillway-log`](docs/spillway-log.md) | recording agent attempts |
| [Model routing](docs/model-routing.md) | the model matrix, the pick, the review |
| [Weekly review](docs/weekly-review.md) | collecting the journals and scheduling the review |
| [Releases](docs/releases.md) | tag, sign, publish; the release key |
| [Read-only GitHub for agents](docs/agents-github-readonly.md) | the agents' token |
| [Glossary](docs/glossary.md) | environment, project, workspace |
| [Desktop view](crates/spillway/ui/README.md) | skeleton of the future desktop interface (fake data) |

## Contents

- Rust workspace (`Cargo.toml`, `crates/`): one repository, one Cargo workspace, one
  version. Eight crates: the five binaries `spillway`, `spillway-env`,
  `spillway-orchestrator`, `spillway-project`, `spillway-log`, and the shared libraries
  `spillway-common` (contract types between client, orchestrator and `spillway-env`),
  `spillway-engine` (container engine abstraction) and `spillway-routing` (model matrix). CI
  (`.github/workflows/ci.yml`) builds, tests and lints on every push, and on a version tag
  (`v*`) drafts a release of the five Linux binaries with their SHA-256 checksums, which the
  operator signs and publishes ([releases](docs/releases.md)).
- [scripts/vps-dev-setup/](scripts/vps-dev-setup/README.md): set up and run a remote
  development environment (Tailscale-only SSH, rootless Podman, Traefik with a wildcard
  certificate, one workspace per branch). Interim Bash tooling; the Rust `spillway-env` will
  replace the Bash `spillway-env` under the same name.
