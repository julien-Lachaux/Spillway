# Spillway

A reusable multi-agent development system, written in Rust (five binaries: `spillway`,
`spillway-env`, `spillway-orchestrator`, `spillway-project`, `spillway-log`). Projects receive Spillway's
managed files through `spillway-project`, which pins the Spillway version per project in a
lock file; upgrading is an explicit command.

The Rust binaries are being written. Until they are delivered, the reference tooling of an
environment is the Bash scripts of [scripts/vps-dev-setup/](scripts/vps-dev-setup/README.md).

| Binary | Where it runs | What works today |
| --- | --- | --- |
| `spillway` | the operator's workstation | `env`, `workspace`, `github`, `project`, `task`, `routing`; `orchestrator` is partly implemented (`assign`, `status`) |
| `spillway-env` | every environment | workspaces, worktrees, routes, repositories, identity, providers and agent sessions, tests on the runner, metrics, requests, `setup`, `install` and `self-update`; `run` is not implemented |
| `spillway-orchestrator` | the workstation, or environments with that role | `routing pick`, `serve` (tasks, agent sessions, tests, reviews), `rpc`, `service` |
| `spillway-project` | workstation, runners, CI | `init`, `sync`, `check`, `agents`, `upgrade`, `prune`, `brief` |
| `spillway-log` | every environment | the attempt journal and its figures |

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
| [Orchestrator](docs/orchestrator.md) | tasks, reviews and publication |
| [Model routing](docs/model-routing.md) | the model matrix, the pick, the review |
| [Weekly review](docs/weekly-review.md) | collecting the journals and scheduling the review |
| [Releases](docs/releases.md) | tag, sign, publish; the release key |
| [Read-only GitHub for agents](docs/agents-github-readonly.md) | the agents' token |
| [Glossary](docs/glossary.md) | environment, project, workspace |
| [Desktop view](crates/spillway/ui/README.md) | the interface of the desktop application (fake data in a browser) |

## Contents

- Rust workspace (`Cargo.toml`, `crates/`): one repository, one Cargo workspace, one
  version. Ten crates: the five binaries `spillway`, `spillway-env`,
  `spillway-orchestrator`, `spillway-project`, `spillway-log`, and the shared libraries
  `spillway-common` (contract types between client, orchestrator and `spillway-env`),
  `spillway-engine` (container engine abstraction), `spillway-routing` (model matrix),
  `spillway-ui-data` (data of the desktop application) and `spillway-ui-commands` (its
  commands). The Tauri shell of the application is a workspace of its own
  ([desktop](docs/desktop.md)). CI (`.github/workflows/ci.yml`) builds, tests and lints on
  pull requests and on pushes to `main` and `develop`, and on a version tag (`v*`) drafts a
  release of the five Linux binaries and the Windows desktop application with their SHA-256
  checksums, which the operator signs and publishes ([releases](docs/releases.md)).
- [scripts/vps-dev-setup/](scripts/vps-dev-setup/README.md): set up and run a remote
  development environment (Tailscale-only SSH, rootless Podman, Traefik with a wildcard
  certificate, one workspace per branch). Interim Bash tooling; the Rust `spillway-env` will
  replace the Bash `spillway-env` under the same name.
