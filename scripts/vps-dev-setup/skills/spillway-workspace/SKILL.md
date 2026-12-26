---
name: spillway-workspace
description: Start every new branch in its own isolated workspace on this environment (Git worktree + running app + HTTPS URL), and tear it down when the branch is done. Use whenever you start work on a new branch, fix or feature, or when asked for the URL of a workspace.
---

# One branch = one workspace (spillway-env workspace)

A *workspace* is what a branch runs on this machine (the *environment*): its worktree, its app
and its URL. `spillway-env` is the CLI of the environment; `spillway-env workspace ...` manages
its workspaces.

On this machine, never work on a feature or fix in the main checkout. Each branch gets its
own Git worktree, its own running copy of the app (with its own disposable database) and its
own URL `https://<slug>.<SPILLWAY_DEV_DOMAIN>` (printed by `spillway-env workspace up`), reachable from the Tailnet only.

## Starting work on a branch

1. Pick a branch name that describes the task (`fix/login-redirect`, `feature/dark-mode`).
2. Create the workspace from the project (clone at `<root>/[<group>/]<project>/repo`,
   root default `~/spillway`):
   ```bash
   spillway-env workspace up <project> <branch>            # or <group>/<project>, or the repo dir
   spillway-env workspace up <project> <branch> --base <ref>
   ```
   The last line printed is the workspace URL. The worktree is
   `<project-dir>/worktrees/<slug>`: **do all the work for this branch there**, not in the
   project's `repo/`.
3. Declare your identity before the first commit, with the exact model and version you run as:
   ```bash
   eval "$(spillway-git-identity <provider/model@version>)"
   ```
   Commits are refused otherwise. Never pass `--human`: it is reserved for the operator.
4. Give the URL to the operator when reporting progress, so they can check the change live.

## While working

- After changes that affect the running app, re-run `spillway-env workspace up <project>
  <branch>`: it is idempotent and re-runs the project's `.spillway/workspace.sh up` (rebuild, restart).
- `spillway-env workspace ls` lists workspaces; `spillway-env workspace stats <slug>` shows CPU
  and RAM. `spillway-env name` and `spillway-env info` describe the environment.
- If `up` fails with "posture_violation", its containers were stopped: each line names the
  container and what it lacks. Fix the project's container settings (README of the tooling,
  "Security of the containers"); never work around the check.
- A "limit_exceeded" warning does not stop anything: a container's limit is above the one it should
  use. Use the `SPILLWAY_CONTAINER_*` values, or propose `[workspace.limits]` in
  `.spillway/project.toml` if the project really needs more.
- If `up` fails with "limit reached", do not remove someone else's workspace: report it to
  the operator.

## Finishing

When the branch is merged or abandoned, and only if the operator agrees:
```bash
spillway-env workspace down <slug>
```
It removes the containers, the database, the route and the worktree. The branch itself is kept.

## Rules

- Exit code 2 with "is now 'spillway-env workspace ...'" means you used a former command: run the
  one the message names.
- Exit code 3 with a message about the layout version means the machine needs an update
  or a migration: stop and report it to the operator. Never try to migrate, move folders
  or edit `/etc/spillway` yourself.
- Never edit `~/.config/spillway/traefik/routes/` by hand: `spillway-env` owns it.
- Never publish a container port on the machine: workspaces are reached through Traefik only.
- A project without `.spillway/workspace.sh` is not ready for workspaces: say so instead of
  improvising one, unless the task is precisely to add it.
- Documents written for or by agents about a project (briefs, test reports, logs, mockups)
  go in `<project-dir>/briefs/`, never in the home root or in a worktree. Reference
  worktrees in a brief by their full path.
