# Data core of the desktop interface

The data layer of the future desktop application, as a pure Rust library
(`crates/spillway-ui-data`). No Tauri, no Node, no SSH: the application's Rust core calls it.

## Decisions it follows

Operator's decisions of 2026-12-22 ("interface data and history") and section 15 of the
`spillway-env` contract:

- No central API. The Rust core queries the environments with `spillway-env` over SSH; the Vue
  view touches neither SSH nor the database.
- Each environment keeps its own CPU and memory records and gives them on demand between two
  instants. The workstation fetches them only to draw a chart or a report, and caches them **in
  memory**.
- SQLite on the workstation **only** for what must survive a restart: the last known state and the
  read notifications. A copy of the runs and of the journal for search is only "possible": not
  built here.
- `environment.history`: `from`, `to`, `step?` (60 s at least), at most 2000 points per answer; a
  gap stays a gap.
- Notifications are computed by the client (2026-12-19): no contract change. The computation is
  in the Rust core, not in the view.

Everything below this line is an implementation choice, open to change.

## Database

- SQLite through `rusqlite`, with SQLite compiled in (`bundled`): no system library needed.
- File: `$XDG_STATE_HOME/spillway/client/ui.sqlite` (default `~/.local/state/...`), next to the
  other files the client keeps. Mode 600, folder 700 when created here. A symbolic link, a
  non-file or a file open to other accounts is refused.
- Migrations: numbered SQL steps, `PRAGMA user_version`, applied in one transaction at opening.
  A database of a newer version, or of another application, is refused and left untouched. A
  damaged database is reported, never deleted by the library.

### Tables

- `last_state(environment, kind, observed_at, body)`: one row per environment and kind (`info`,
  `stats`, `workspaces`, `repositories`, `checks`, `runs`, `worktrees`), replaced at each save. `body` is the JSON of
  the contract type, 1 MiB at most. A body that no longer decodes (the types changed) counts as
  absent.
- `open_issue(key, since)`: when each condition that is still true was first seen (see below).
- `read_notification(id, read_at)`: the identifiers the caller marked as read. The caller defines
  them (opaque text, 200 bytes at most); they must be stable from one computation to the next.

### Purge

Run by the caller, never on its own:

- the state of environments that are no longer in the client's list (`local` is always kept);
- the read marks older than 90 days whose notification the caller no longer computes. A mark whose
  notification still exists is kept at any age, so it does not come back as unread.

## Curves (memory only)

A cache per environment and step:

- Steps are whole minutes. The environment counts its steps from `from`, so the cache asks for
  ranges aligned on multiples of the step: answers then merge without shifting.
- The cache says which ranges are missing, each short enough for 2000 points.
- The last 2 minutes are never considered complete (the collector writes a minute once it is over),
  so they are asked again.
- An answer is checked before it is kept: same step as asked, at most 2000 points, finite values,
  readable times. Points outside the range or off the grid are dropped.
- A gap stays a gap. Past 200 000 points in memory, the least recently used series go first (the one in use
  stays).
- Nothing is written to disk.

## What the core computes

The view derives nothing that must stay the same from one run to the next.

### What needs attention

The core takes the snapshots of the environments, the alert thresholds and the time, and returns
the issues, most severe first. Current measures and states are only judged on a reachable
environment: a silent one raises nothing but its status.

An issue is `{id, severity, environment, read, type, ...}`, `severity` being `danger` or `warning`; the
view writes the text from `type` and the values.

`id` is the notification identifier: `<environment>/<kind>/<object>/<occurrence>`.

| Part | Value |
| --- | --- |
| `environment` | its name, or its address when it has none |
| `kind` | `status`, `limit`, `cpu`, `memory`, `workspace-failed`, `workspace-containers`, `check`, `warning`, `update`, `task-failed`, `task-approval`, `task-review` |
| `object` | the workspace, check, warning code, version or task concerned; `-` when the kind has one only |
| `occurrence` | when the workstation first saw the condition (UTC, RFC 3339) |

No contract field says since when a condition holds, so the core keeps the time of the first
observation in the database (`open_issue`). A condition that ends is forgotten, so that it comes
back as a new, unread notification. While an environment is silent, what it had raised is kept.

### Projects

The projects of every environment, grouped by `[<group>/]<project>`, from repositories and
workspaces; each clone and workspace names its environment.

### Last known runs and worktrees

The database also keeps `runs` and `worktrees`. A silent environment answers with what was read
last and when (`observed_at`); it is shown as old, with no action on it. "Unknown" is only said
when nothing was ever read (decision of 2026-12-22 about the last known state).

## Tauri commands

One command per method of the view's `DataClient` (`crates/spillway/ui/src/data/client.ts`),
with the JSON names of the contract.

They are built in `crates/spillway-ui-commands`, without Tauri: `App::dispatch(name, args)` runs
one command over the client's own list and transport (`spillway` library). The view's
`tauriClient` (`src/data/tauri.ts`) invokes them over an injectable `invoke`; outside the
application it keeps the fake client. The Tauri shell (`crates/spillway/src-tauri`,
`docs/desktop.md`) opens one `App`, declares each name of `COMMANDS` with
`rename_all = "snake_case"`, forwards to `dispatch` off the main thread, and returns the
`{code, message}` of a failure as the error.

A reading that can be old is `{items, observed_at}`: `observed_at` is null for a current answer,
and the time of the reading for a remembered one. A command that has nothing to give fails.

### Reads

| Command | Arguments | Result | Source |
| --- | --- | --- | --- |
| `list_environments` | | snapshots | `spillway env ls`, last state |
| `attention` | | issues | core |
| `projects` | | project groups | core |
| `history` | `environment`, `from`, `to`, `step` | curve | `environment.history`, memory cache |
| `list_runs`, `list_worktrees` | `environment` | reading | `run.list`, `worktree.list`, last state |
| `list_routes` | `environment` | routes | `route.list` |
| `containers`, `logs` | `environment`, `slug` | usage, lines | `workspace.stats`, `workspace.logs` |
| `orchestrators` | | processes and per-project place | orchestrator `status` |
| `list_tasks` | | tasks | orchestrator `task.list`, `task.show` |
| `activity` | | events, newest first | orchestrator `event.list` |
| `journal` | | attempt events | `journal.export` of each environment |
| `configuration` | | thresholds, shortcuts, providers, versions | client settings, `provider.list` |
| `provider_test` | | as `configuration` | `provider.list` with `test: true` |

### Actions

Each runs one command and answers once it is done, or fails with its code and message. The core
refuses an action on an environment that is not reachable and compatible, whatever the view shows.

| Command | Arguments | Runs |
| --- | --- | --- |
| `workspace_down` | `environment`, `slug` | `workspace.down`, never with `force` |
| `check_environment` | `environment` | `environment.check` |
| `task_stop`, `task_retry` | `orchestrator`, `task` | `task.stop`, `task.retry` |
| `task_approve` | `orchestrator`, `task` | `task.approve`, the level of the task, by `operator` |
| `task_create` | `orchestrator`, `project`, `title`, `type`, `instructions`, `level`, `agent`, `language?`, `environment?` | `task.create`; answers with the task's id |
| `project_move` | `project`, `from`, `to` | as `spillway task move`: `project.export`, `project.import`, `project.assign`, `project.release` |
| `save_configuration` | `shortcuts_enabled?`, `thresholds?`, `shortcuts?` | client settings; what is not given is kept |
| `mark_read` | `ids` | the database |

An action that removes or stops something is confirmed in the view first. The actor is
`operator`.

### How the core answers

- The gate of an action: the name is in the client's list, and `version` answers now with a shared
  contract (for a task, the orchestrator's `version` too). What was collected earlier never opens
  it. Reads of one environment pass the same gate, unless the curve is already in memory.
- `list_environments`, `attention`, `projects`, `tasks` and the other commands that need every
  environment share one collection for 5 seconds; an action drops it.
- A command that reads every environment also runs `environment.check`: it only reports.
- An environment that does not answer shows the last known state. One that answers shows nothing
  old: what it did not say is unknown.
- An orchestrator that does not answer keeps the first-seen times of its tasks' notifications.
- At most 500 tasks are read per orchestrator; beyond, it is named in `missing`.
- Settings of the interface: `ui.toml` next to `environments.toml` (`shortcuts_enabled`,
  `[thresholds]`, `[shortcuts]`). A threshold is from 1 to 100. A key is one character: a letter
  after `g`, or a letter other than `g`, `/` or `?` for `palette` and `task-new`; none is used twice.
- A provider that was not tested has `responds: null`. `run.list`
  is not implemented by `spillway-env`: `list_runs` fails with `unknown_command`.
- The orchestrator is called as `spillway-orchestrator version|rpc`, locally or over SSH with the
  same options and pinned host key as `spillway-env`.

## Not here

The data core has no SSH transport and makes no query: the command layer does, with the client's
transport. The view and the Tauri shell are elsewhere. Purging the database is not wired yet, and
there is no per-environment alert threshold. No command of the view adds an environment or a
project, nor links GitHub.
