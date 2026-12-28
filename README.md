# Spillway

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="crates/spillway/ui/src/assets/logotype-on-dark.svg">
  <img src="crates/spillway/ui/src/assets/logotype-on-light.svg" alt="" width="324" height="96">
</picture>

[Français](README.fr.md)

A reusable multi-agent development system, written in Rust (five binaries: `spillway`,
`spillway-env`, `spillway-orchestrator`, `spillway-project`, `spillway-log`). Projects receive Spillway's
managed files through `spillway-project`, which pins the Spillway version per project in a
lock file; upgrading is an explicit command.

The Rust binaries are being written. Until they are delivered, the reference tooling of an
environment is the Bash scripts of [scripts/vps-dev-setup/](scripts/vps-dev-setup/README.md).

| Binary | Where it runs | What works today |
| --- | --- | --- |
| `spillway` | the operator's workstation | `env`, `workspace`, `github`, `project`, `task`, `routing`; `orchestrator` is partly implemented (`assign`, `status`) |
| `spillway-env` | every environment | workspaces, worktrees, routes, repositories, identity, providers and agent sessions, tests on the runner, the runs of a runner, metrics, requests, `setup`, `install` and `self-update` |
| `spillway-orchestrator` | the workstation, or environments with that role | `routing pick`, `serve` (tasks, agent sessions, tests, reviews), `rpc`, `service` |
| `spillway-project` | workstation, runners, CI | `init`, `sync`, `check`, `agents`, `upgrade`, `prune`, `brief` |
| `spillway-log` | every environment | the attempt journal and its figures |

`--help` on each lists its commands.

## Documentation

In [English](docs/en/README.md) and in [French](docs/fr/README.md): start with
[getting started](docs/en/guide/start.md). The same pages make a site, built with
[mdBook](https://rust-lang.github.io/mdBook/) by `scripts/docs/build.sh` and published on GitHub Pages
from `main` once Pages is turned on for the repository. The site also shows the design system
(Storybook), one copy per version, built by `scripts/docs/design-system.sh`.

| Guide | About |
| --- | --- |
| [Getting started](docs/en/guide/start.md) | from the first launch to the first workspace |
| [Set up GitHub](docs/en/guide/github.md) | your GitHub App and your account |
| [Troubleshooting](docs/en/guide/troubleshooting.md) | the messages, and what to do |
| [Installing and updating](docs/en/install.md) | the binaries of an environment |
| [Desktop application](docs/en/desktop.md) | building and running the interface |
| [Every page](docs/en/README.md) | the commands, the orchestrator, the model routing |
| [Releases](docs/en/releases.md) | tag, sign, publish; the release key |
| [Desktop view](crates/spillway/ui/README.md) | the interface of the desktop application (fake data in a browser) |

## Contents

- Rust workspace (`Cargo.toml`, `crates/`): one repository, one Cargo workspace, one
  version. Ten crates: the five binaries `spillway`, `spillway-env`,
  `spillway-orchestrator`, `spillway-project`, `spillway-log`, and the shared libraries
  `spillway-common` (contract types between client, orchestrator and `spillway-env`),
  `spillway-engine` (container engine abstraction), `spillway-routing` (model matrix),
  `spillway-ui-data` (data of the desktop application) and `spillway-ui-commands` (its
  commands). The Tauri shell of the application is a workspace of its own
  ([desktop](docs/en/desktop.md)). CI (`.github/workflows/ci.yml`) builds, tests and lints on
  pull requests and on pushes to `main` and `develop`, and on a version tag (`v*`) drafts a
  release for Linux and Windows, on x86_64 and ARM64, with its SHA-256 checksums,
  which the operator signs and publishes ([releases](docs/en/releases.md)).
- [scripts/vps-dev-setup/](scripts/vps-dev-setup/README.md): set up and run a remote
  development environment (Tailscale-only SSH, rootless Podman, Traefik with a wildcard
  certificate, one workspace per branch). Interim Bash tooling; the Rust `spillway-env` will
  replace the Bash `spillway-env` under the same name.

## License

Copyright The Spillway authors. Spillway is under the [Apache License 2.0](LICENSE).

One exception: the files that `spillway-project` copies into a project (agent definitions and
instructions, pre-push hook, definition schema) are under
[MIT-0](crates/spillway-project/LICENSE-MIT-0), which asks for nothing, not even a notice. Your
project keeps its own license.

Each release comes with the licenses of its dependencies, in `THIRD-PARTY-LICENSES.txt`
([how](docs/en/releases.md#the-licences-of-the-dependencies)).
