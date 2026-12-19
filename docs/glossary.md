# Glossary

Spillway organises work in three levels: **environment → project → workspace**.

| Term | Meaning | In code |
|---|---|---|
| **Environment** | A machine that runs agents and tests: a remote server, a workstation or a virtual machine. It has an operator-chosen name and its own resource limits (CPU, RAM, parallel tests and agents), shared by all its projects. Its address is the "environment address". | `environment` |
| **Project** | A Git repository deployed on an environment, with its `.spillway/` folder (definition file, lock file, hook). An environment hosts several projects. | `project` |
| **Workspace** | What one branch or ticket runs inside a project: its Git worktree, its running app (containers) and its HTTPS URL. A project has several workspaces. | `workspace` |

Example: environment `dev-server-1`, project `example-website`, workspace `ticket-47`, reachable
at `https://ticket-47.dev.example.com`.

## Notes

- The word "host" is not used for the machine. The binary that runs on each environment is
  `spillway-env` (formerly planned as `spillway-host`): `spillway-env setup`, `spillway-env name`,
  `spillway-env workspace up|down|ls|stats`.
- "Workspace" replaced "space" on 2026-12-19, to avoid confusion with the spaces of other
  tools (such as herdr) used alongside Spillway.
- "VPS" is not used either: an environment is not necessarily a VPS.
- The interim Bash tooling ([scripts/vps-dev-setup/](../scripts/vps-dev-setup/README.md))
  predates the term "workspace" (renaming specified in
  [specs/spec-spillway-env-cli.md](../specs/spec-spillway-env-cli.md)): `spillway-env`, `verify-envs.sh`, `SPILLWAY_ENV_*`, `MAX_ENVS`,
  the `env-<slug>` container prefix and the `.spillway/env.sh` hook all refer to workspaces.
