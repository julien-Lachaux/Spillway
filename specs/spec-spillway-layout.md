# Task 2: one working folder per project on the VPS (`~/spillway/[<group>/]<project>/`)

Area: `scripts/vps-dev-setup/`. Scope `vps`. Implementation by a rotation model, review by Claude
(see the area's `CLAUDE.md`). Tier: to be assigned by the operator.

**Depends on task 1** (`spec-spillway-migrations.md`): this task is layout version 2. It ships as
migration `0002-project-folders.sh` and bumps `LAYOUT_VERSION` to 2 in every guarded script.

## Why

On an environment the agent's working files are spread over three top-level folders with three
different layouts:

| What | Today | Set by |
| --- | --- | --- |
| Clones | `~/repos/<forge>/<owner>/<repo>` | `repo-add` |
| Worktrees | `~/worktrees/<repo>/<slug>` | `spillway-env workspace up` |
| Briefs, test reports, logs, mockups | `~/briefs/` (flat, every project mixed) | nobody: improvised by an orchestrator session |

Operator's decisions (2026-12-10): one working folder per project, with no forge or owner
level, optionally inside a group, under a configurable root:

```
<root>/                   # default ~/spillway, configurable
  <project>/
    repo/                 # the clone (repo-add)
    worktrees/<slug>/     # one per workspace (spillway-env)
    briefs/               # orchestrator documents: briefs, test reports, logs, mockups
  <group>/                # optional, one level only
    .spillway-group       # marker: this folder is a group, not a project
    <project>/
      repo/  worktrees/  briefs/
```

## Rules

- **Root.** New key `SPILLWAY_ROOT` in `/etc/spillway/environment.conf` (root-owned, already
  holds `SPILLWAY_MAX_WORKSPACES`), parsed like `SPILLWAY_MAX_WORKSPACES`, never sourced. Precedence: `SPILLWAY_ROOT` in the
  environment (tests, `verify-workspaces.sh`), then the file, then `$HOME/spillway`. It must be an
  absolute path without `..`; anything else is an error. It replaces `REPOS_DIR` (repo-add)
  and `WORKTREES_DIR` (spillway-env). Generalise the `max_workspaces` parser into a
  `conf_get <file> <key>` pure helper. (Since 2026-12-22 it lives once, in
  `bin/spillway-settings.sh`, installed next to the tools, which source it.)
- **Project name.** The last segment of the forge path, unchanged (`git@github.com:o/my_site.git`
  gives `my_site`). `parse_url` already restricts the characters.
- **Groups.** A group is a folder directly under the root holding a `.spillway-group` marker
  and projects. One level only: no group inside a group. A group name must not be a project
  name at the root, and the other way round.
  Since 2026-12-26 the marker may hold a description and a shared context
  ([spec-groups.md](spec-groups.md)); an empty one stays valid.
- **Project reference.** Commands take `<project>` or `<group>/<project>`. A bare name resolves
  if exactly one project has it (at the root or in any group); if several do, refuse and list
  the `<group>/<project>` candidates.
- **Name collision.** Two projects with the same name in the same place are refused, with a
  message that suggests `--group`. The same name in two different groups (or at the root and in
  a group) is allowed: that is what groups are for.
- **No symlinks.** None for transition (`~/repos`, `~/worktrees`, `~/briefs`) and none in the
  layout: one real path per thing.

## Changes

### `bin/repo-add.sh`

- `repo-add <url> [--group <group>]`. The group is created (folder + marker) if missing.
- New pure helpers, unit-tested: `project_name <path>` (last segment) and
  `project_dir <root> <group> <project>`.
- Clone target: `<root>/[<group>/]<project>/repo`. Also create `worktrees/` and `briefs/`
  (idempotent).
- Collision checks above, before generating a key or writing the SSH alias. Re-running on the
  same URL and group stays idempotent (same origin alias: `set-url` + `fetch`, as today).
- `--list`: one line per project, `<project>` or `<group>/<project>`, with its SSH alias.
- SSH aliases, deploy keys and `known_hosts.forges` do not change.

### New `bin/spillway-group.sh` (installed as `spillway-group`)

```bash
spillway-group ls                         # groups and their projects
spillway-group create <group>             # folder + marker; refuses a project name
spillway-group move <project-ref> <group> # move a project into a group (created if missing)
spillway-group move <project-ref> --root  # move it back to the root
```

`move` relocates the whole project folder, so it needs the same relinking as migration 0002
below: `git worktree repair`, rewrite of `REPO=`/`WORKTREE=` in the state files, re-run of the
project hook for each live workspace, rename of the Claude Code history folders and
`~/.claude.json` keys. The two implementations stay separate: a migration is frozen and never
calls a `bin/` script (task 1 contract); both are tested. Guarded by `LAYOUT_VERSION=2`. Same
preconditions as the migration (no process with its working directory in the project,
clean worktrees unless `--allow-dirty`), `--dry-run` supported. `create` and `move` are
idempotent. Group removal is out of scope (an empty group can be removed by hand).

### `bin/spillway-env.sh`

- `up` accepts a project reference or a path: `spillway-env workspace up <project-ref|repo-dir> <branch>`.
- The resolved toplevel must be `<root>/<project>/repo` or `<root>/<group>/<project>/repo`
  (group with its marker); anything else is refused ("not a Spillway project, clone it with
  repo-add").
- Worktree: `<project-dir>/worktrees/<slug>`. Remove `WORKTREES_DIR`.
- State files keep `REPO=` and `WORKTREE=` (now the new paths). Slugs and URLs do not change
  (still global, `https://<slug>.<SPILLWAY_DEV_DOMAIN>`), including after a `spillway-group move`.

### `verify/verify-workspaces.sh`

- Run with `SPILLWAY_ROOT` set to a `mktemp -d` and the demo repo created at
  `$SPILLWAY_ROOT/spillway-demo/repo`, so the check never writes into the real root.
- `no_leftovers` checks `$SPILLWAY_ROOT/spillway-demo/worktrees/<slug>`.

### Tests (`tests/*.bats`)

- `conf_get`: key present, absent, junk values, commented lines; root validation (relative
  path, `..`).
- `repo-add.bats`: `project_name` cases (GitHub, GitLab subgroup, `.git` suffix, trailing
  slash), `project_dir` with and without a group, collision refused at the same place and
  allowed in another group.
- `spillway-env.bats`: the lifecycle setup clones into `$SPILLWAY_ROOT/demo/repo`. New cases:
  `up demo <branch>` (by name) and `up grp/demo <branch>` work; an ambiguous bare name is
  refused; the worktree lands in `<project-dir>/worktrees/<slug>`; `up` on a repo outside the
  layout is refused; `down` removes the worktree and leaves `repo/` and `briefs/` untouched.
- New `spillway-group.bats`: `create` (idempotent, refuses a project name, refuses nesting);
  `move` lifecycle on a throwaway `HOME` with a live workspace (state rewritten, hook re-run,
  `git worktree list` points to the new paths) and a worktree without a workspace; `move --root`
  back; refusal when a process has its working directory inside the project.

### Docs

- `README.md` (repo-add, spillway-env, new spillway-group section, Limits section for the new
  `SPILLWAY_ROOT` key) and `skills/spillway-workspace/SKILL.md`: new paths, project references,
  `spillway-env workspace up <project> <branch>`.
- `SKILL.md`, new rule under "Rules": documents written for or by agents about a project
  (briefs, test reports, logs, mockups) go in `<project-dir>/briefs/`, never in the home root
  or in a worktree. Reference worktrees in a brief by their full path.
- Area `CLAUDE.md`: "never in `~/repos` directly" becomes "never in a project's `repo/`
  directly"; add to Conventions: "No symlinks, except for a precise need explained in a comment
  next to the `ln`."
- `spillway-update` (task 1) installs `spillway-group` with the other `bin/` scripts.
- The operator updates `claude/plan-setup-vps-dev.md` and `contexte.md` in the claude.ai Project.

## Migration `migrations/0002-project-folders.sh`

`# run-as: agent`. Follows the task 1 contract (`plan`, `check`, `apply`, idempotent, frozen,
self-contained). It moves every project to the root (no group); the operator can group them
afterwards with `spillway-group move`. It reads `SPILLWAY_ROOT` and `EDGE_NETWORK` (default
`edge`) from `/etc/spillway/environment.conf` like the `bin/` scripts (copy of `conf_get`):
it runs under `env -i`. Header `# requires: git python3 find sed`. `plan` warns that each
live environment whose worktree moves is restarted by running the project's own
`up` hook (code from the project's repository) as the agent user.

**`check`** (refuses otherwise, with the reason):
- No process of the agent has its working directory under `~/repos` or `~/worktrees`
  (`/proc/*/cwd`): no Claude Code, VS Code server or shell session open on a project.
- Every worktree is clean. Since `spillway-migrate` has no options, a dirty worktree blocks: the
  operator commits, stashes or removes it first (moving would not lose the work, but the operator
  must know it is there).
- No two clones under `~/repos` share a project name (`<forge>/<owner>/<name>`): the migration
  cannot choose a group for them. The message lists them.
- No `<root>/<project>` exists yet with a different origin.

**`apply`**, for each clone `~/repos/<forge>/<owner>/<project>`:
1. `mv` the clone to `<root>/<project>/repo`.
2. List the worktrees with `git worktree list --porcelain` (not by scanning folders), `mv` each
   one from `~/worktrees/<project>/<slug>` to `<root>/<project>/worktrees/<slug>`, then
   `git -C <root>/<project>/repo worktree repair <new paths...>` and `git worktree prune`.
3. For the worktrees that have a state file in `~/.local/state/spillway/envs/` (and only those),
   rewrite `REPO=` and `WORKTREE=`, then run the project hook (`up`) from the new
   worktree with the same environment variables `spillway-env` passes (rebuilt from the state
   file), so the containers restart from the new path. Do not call `spillway-env`: frozen.
4. Claude Code history is keyed by path: rename each `~/.claude/projects/<old>` folder to the
   new encoded path (every character outside `[A-Za-z0-9]` becomes `-`) and rewrite the
   matching keys of `projects` in `~/.claude.json` (backup next to it first, edit with Python).
   Match by prefix, so the history of worktrees already deleted moves too.
   **Unverified:** that renaming is enough for `claude --resume`. The implementer checks it on a
   throwaway Claude Code project before the migration is released; the operator checks it again
   on a small project right after the real run.
5. Create `<root>/<project>/worktrees/` and `briefs/`.

Then remove `~/repos/<forge>/...` and `~/worktrees/` once empty (including the leftover empty
`~/worktrees/spillway-demo` from an earlier `verify-workspaces` run).

`~/briefs/` is not moved (the migration cannot know which project it belongs to). `plan` and
`apply` print a line about it if it exists. On today's VPS everything in it belongs to the
project; the operator moves it by hand right after:

```bash
mv ~/briefs/* <root>/<project>/briefs/ && rmdir ~/briefs
```

Briefs of closed lots keep their old paths: they are a record. Briefs of lots still open give
absolute worktree paths that agents follow: run the migration between lots, or rewrite
`/home/spillway-agent/worktrees/` to the new path in those briefs only.

**Test** (`tests/migration-0002.bats`, throwaway `HOME`): a fixture with two projects, a worktree
with a state file, a worktree **without** one (a real case on the VPS: a project with
several worktrees and no workspace), a fake `~/.claude/projects` and `~/.claude.json`, and a stub hook. Cases: `plan`
lists every move and changes nothing; `apply` result; second `apply` is a no-op; `check` refuses
on a dirty worktree, an open working directory and a duplicate project name.

Old paths found on the VPS (2026-12-10 grep over the clones, `~/.claude`, shell and Git
config): only the installed skill and Spillway's own docs, plus runtime state of one
project's Claude hooks (`.claude/hooks/state`, `audit.log`), which is history and stays.

## Rollout on the VPS

1. Task 1 is merged and installed (`layout-version` = 1).
2. Merge this task, then `spillway-update` with its archive. From then on, the layout commands
   refuse (exit 3) until the migration: no agent can create anything in the old layout.
3. If the root is not the default, set `SPILLWAY_ROOT` in `/etc/spillway/environment.conf`.
4. When no project session is running: `spillway-migrate apply` (plan, confirmation, journal).
5. Move `~/briefs` by hand, check `claude --resume` on a small project.

## Done when

- `shellcheck -S warning scripts/vps-dev-setup/*/*.sh` and `bats scripts/vps-dev-setup/tests/`
  pass.
- On the VPS, after `spillway-update` and `spillway-migrate apply`: `spillway-migrate status`
  says version 2, up to date; `repo-add --list` and `spillway-env workspace ls` show every repo and
  workspace, each workspace URL answers, `verify-workspaces.sh` passes, `~/repos`, `~/worktrees`
  and `~/briefs` are gone, and `claude --resume` from a project's `repo/` lists its old sessions.

## Out of scope

- Per-project slugs or URLs (slugs stay global).
- Migrating `spillway-env` into the socle.
