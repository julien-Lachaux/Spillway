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
  `stats`, `workspaces`, `repositories`, `groups`, `checks`, `runs`, `worktrees`, and `seen`,
  `seen-orchestrator`: the last reading events are compared with; `told`: the notifications the
  watcher already saw), replaced at each save. `body` is the JSON of
  the contract type, 1 MiB at most. A body that no longer decodes (the types changed) counts as
  absent.
- `open_issue(key, since)`: when each condition that is still true was first seen (see below).
- `event(id, at, recorded_at, environment, fact)`: what the workstation observed (see "Who records
  what"). `fact` is JSON: a type, identifiers and stable codes. Kept 90 days, 5000 lines at most.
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

An issue is `{id, severity, environment, since, read, type, ...}`, `severity` being `danger` or
`warning` and `since` the time of the first observation; the view writes the text from `type` and the values.
What failed is `danger`: a task, a workspace, a check, an environment that does not answer or speaks another
contract. A host key to confirm is a `warning`.

`id` is the notification identifier: `<environment>/<kind>/<object>/<occurrence>`.

| Part | Value |
| --- | --- |
| `environment` | its name, or its address when it has none |
| `kind` | `status`, `limit`, `cpu`, `memory`, `workspace-failed`, `workspace-containers`, `check`, `warning`, `update`, `task-failed`, `task-approval`, `task-review`, `task-publish`, `task-decide`, `key`, `commands` |
| `object` | the workspace, check, warning code, version, task or project concerned; for `commands`, a digest of the fingerprints that wait, so that another command is another notification; `-` when the kind has one only |
| `occurrence` | when the workstation first saw the condition (UTC, RFC 3339) |

No contract field says since when a condition holds, so the core keeps the time of the first
observation in the database (`open_issue`). A condition that ends is forgotten, so that it comes
back as a new, unread notification. While an environment is silent, what it had raised is kept.

### Who records what

An event is recorded where a dated record already exists; the workstation only records what nobody
else keeps. No component gains a journal of its own.

| Events | Recorded by | Read with |
| --- | --- | --- |
| attempts: start, finish, review, approval | `spillway-log` on each environment | `journal.export` |
| passes of the rules | the orchestrator | `rule.runs` |
| tasks closed as done, their pull request | the orchestrator | `event.list`, `task.show` |
| runs | the queue of each runner | `run.list` |
| workspaces, environments, projects of an environment, keys found revoked, trust given to a repository or taken back from the application, versions, orchestrators and their projects | **the workstation** (table `event`) | the database |

How the workstation records:

- It compares two successive readings of an environment that answers, or of an orchestrator. The
  first reading is only a starting point: it gives `environment-added`, and `update-available` when
  it applies, never one event per workspace that was already there.
- An event takes the date the source gives, never later than now; else the time of the observation.
  What changed while the application was closed is dated when it opens, and what was done and undone
  between two readings is not seen. This is the price of having no journal on the environments.
- `update-available` compares the version of the environment with the client's own. Nothing is asked
  of GitHub, so a published release newer than the client is not announced.
- Removing an environment records `environment-removed`; its earlier events stay until they expire.
- **Never recorded**: a message, an output, a text of a model, the `note` of a pass, the error text
  of a workspace (its code is kept). Names of branches and projects are untrusted: control and
  bidirectional characters are removed, 200 bytes are kept, and the view writes them as text.

### Notices

What has ended, beside the issues, which are still true. A notice is
`{id, at, severity, environment, read, type, ...}`:

| `type` | When | `severity` |
| --- | --- | --- |
| `run-failed` | a run ended `failed`, `timeout` or `disconnected`; not a cancelled one | `danger` |
| `task-done` | the orchestrator closed a task as done | `ok` |
| `pull-request-merged` | the same, when the pull request of the task is `merged`: one notice, not two | `ok` |
| `environment-updated` | the version of an environment changed | `info` |
| `update-available` | an environment is older than the client | `info` |

Only what ended after the first reading of the environment is given, for 30 days, 200 at most: a new
environment does not bring its past as unread. The view lists the issues (by `since`) and the
notices (by `at`) together, newest first; the overview only has the issues.

### Alerts of the system

`App::watch` reads the environments, computes the issues and the notices, and gives what is new to
the shell, which tells the system. The window does not take part: it can be closed.

| Setting (`[notifications]`) | Default | Alert |
| --- | --- | --- |
| `task_done` | on | `task-done`, and `pull-request-merged` when its own setting is off |
| `task_failed`, `review`, `approval` | on | `task-failed`; `task-review`, `task-publish` and `task-decide`; `task-approval` |
| `commands` | on | `commands`, when one of them was not waiting before |
| `run_failed` | on | `run-failed` |
| `threshold` | on | `cpu`, `memory` |
| `unreachable` | on | `status` of an environment that no longer answers |
| `pull_request_merged` | off | `pull-request-merged` |
| `update` | off | `update` (refused or failed), `update-available` |

- **An alert can be read on a locked screen.** It has a fixed title and the name of an environment
  or a project, only when that name is plain (letters, digits, `.`, `_`, `-`, `/`, 80 bytes at
  most): some desktops read markup in an alert. Never a title, a branch, a label, an address, a
  command, a message or a text of a model.
- An alert is given once, across restarts. What was there at the very first watch, what was read in
  the window, what came during a pause or while its setting was off is never told later.
- A command is known by its environment, its project, its name and its fingerprint: approving one of
  several does not tell the rest again, another content of a script does, and so does the same content
  in another project. One approved, then asked again, is told again.
- A measure or a connection that comes and goes is told once in 30 minutes. More than three alerts
  at once are told as a number.

### Projects

The projects of every environment, grouped by `[<group>/]<project>`, from repositories and
workspaces; each clone and workspace names its environment.

### Groups

The groups of every environment ([spec](spec-groups.md)), from `group.list` and the projects:
`{name, values, places}`. `values` has one entry per distinct `{description, context}` with its
`environments`; a marker that says nothing has none. One entry is the value of the group; with
several, none is current, whatever `updated_at` says. `places` gives, for each `dev` environment, its
`state` (`same`, `different`, `missing`, `outdated` when its `spillway-env` does not know the groups,
`unknown` when they could not be read) and its shared context.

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
`docs/en/desktop.md`) opens one `App`, declares each name of `COMMANDS` with
`rename_all = "snake_case"`, forwards to `dispatch` off the main thread, and returns the
`{code, message}` of a failure as the error.

A reading that can be old is `{items, observed_at}`: `observed_at` is null for a current answer,
and the time of the reading for a remembered one. A command that has nothing to give fails.

### Reads

| Command | Arguments | Result | Source |
| --- | --- | --- | --- |
| `list_environments` | | snapshots | `spillway env ls`, last state |
| `attention` | | issues | core |
| `notices` | | `{items, missing}`: what has ended, newest first | `run.list`, orchestrator `event.list` and `task.show`, database |
| `projects` | | project groups | core |
| `groups` | | groups, their values and places | core |
| `history` | `environment`, `from`, `to`, `step` | curve | `environment.history`, memory cache |
| `list_runs`, `list_worktrees` | `environment` | reading | `run.list`, `worktree.list`, last state |
| `list_routes` | `environment` | routes | `route.list` |
| `containers`, `logs` | `environment`, `slug` | usage, lines | `workspace.stats`, `workspace.logs` |
| `orchestrators` | | processes and per-project place | orchestrator `status`; the workstation is asked whatever its roles say, as soon as it has the program |
| `list_tasks` | | tasks | orchestrator `task.list`, `task.show` |
| `local_now` | | `{workspaces, orchestrator, tasks}` of the workstation alone, each `null` when it did not say; `null` when the workstation did not answer the last collection, or before the first | `workspace.list`, orchestrator `status`, `task.list`, without any connection |
| `activity` | | events, newest first | orchestrator `event.list` |
| `journal` | | `{items, missing, unreadable: [{environment, lines}]}`: 2000 lines at most, newest first; each is `{environment, at}` with an `entry`, an `event` or a `pass`. `unreadable`: how many attempt lines the environment or this client could not read | `journal.export`, database, orchestrator `rule.runs` |
| `configuration` | | thresholds, shortcuts, providers, `unanswered` (environments that gave none), `welcome`, `defaults`, `notifications`, `version` (the client's) | client settings, `provider.check` of every development environment |
| `provider_test` | `provider?` | as `configuration` | `provider.check` with `test: true` |
| `provider_settings` | `environment`, `look_for` | the providers as their file says them, never a key | `provider.show` |
| `provider_save` | `environment`, `wanted`, `write` | `{written, file, section, egress_file, domains_added, egress}`; without `write`, what would be written | `provider.set` |
| `provider_key` | `environment`, `provider`, `key` | nothing; refused before it is sent to a remote environment | `provider.set-key` |
| `provider_remove` | `environment`, `provider` | nothing | `provider.remove` |
| `model_matrix` | | `{levels, models, public_projects, level_5_projects, level_5_agents, problem}`, the models in the order of the pick, each with its `private_code` | the workstation's `routing.toml` |
| `latest_release` | | `{latest}`, `null` when none is published | the public list of releases |
| `environment_update` | `environment`, `version` | `{pending}`; refused unless `version` is stable and newer | `environment.request-update` |
| `rules` | | `{items, missing}`: the rules of each project with their switches, and the orchestrators that did not give theirs | orchestrator `rule.list` |
| `rule_runs` | `orchestrator`, `project`, `rule` | passes, newest first | orchestrator `rule.runs` |
| `project_agents` | `environment`, `project` | `{base, defined, mode, agents}`: each agent of the catalogue, active or not and why; `mode`: `standard`, `sandbox`, `container`, or `unknown` for a value of `agents.isolation` this version does not know | `project.definition`, `spillway-project` catalogue |
| `trusted_repositories` | `environment` | `{problem, repositories}`: each clone, then what is trusted and not there, `{repository, project, trusted, mode}`; `project` is `null` without a clone, `mode` is the one of `project_agents` or `null` when it is not known; `problem`: why the environment cannot use its list, nothing is trusted then | `trust.list`, `repo.list`, `project.definition` |
| `approvals` | | `{items, skipped, missing}`: the commands that wait, with their files and what changed; what cannot be reviewed; the environments that did not say | `project.review` with `pending` and `contents` |
| `key_check` | `environment`, `project` | `{state}`: `active`, `revoked` or `unknown` | `repo.check`, on request |
| `key_show` | `environment`, `project` | `{title, public_key}`: the public half of the deploy key of a clone, to add on GitHub again | `repo.prepare`, without `rotate` |

### Actions

Each runs one command and answers once it is done, or fails with its code and message. The core
refuses an action on an environment that is not reachable and compatible, whatever the view shows.

| Command | Arguments | Runs |
| --- | --- | --- |
| `workspace_up` | `environment`, `project`, `branch`, `base?` | `workspace.up`; answers with the slug |
| `workspace_down` | `environment`, `slug` | `workspace.down`, never with `force` |
| `workspace_down_merged` | `environment`, `slug` | `workspace.down`, never with `force`, for a workspace whose work is merged. GitHub and the environment are asked at that moment, never what was shown: refused with `not_on_github`, `not_merged`, `not_all_merged` (its commit, from `workspace.changes`, is not the last one of the merged pull request) or `worktree_dirty` |
| `workspace_open` | `environment`, `slug` | `workspace.show`, then opens its URL in the browser |
| `worktree_remove` | `environment`, `path` | `worktree.remove`, never with `force` |
| `route_remove` | `environment`, `address` | `route.remove` |
| `route_probe` | `environment`, `host` | `route.list` with `probe`; answers with that route |
| `environment_remove` | `environment` | as `spillway env rm` |
| `environment_limit` | `environment`, `key` (`max_workspaces` or `max_runs`), `value` | `environment.request-limit`; answers `{pending}` |
| `environment_roles` | `environment`, `roles` | `environment.request-roles`; answers `{pending}` |
| `environment_runner` | `environment`, `runner` (a name, or `null`) | `environment.request-runner`; answers `{pending}` |
| `identity_status` | `environment` | `identity.status`: what is set, never an address |
| `identity_setup` | `environment`, `github`, `gitlab` | `identity.setup`; both addresses, which no answer repeats |
| `check_environment` | `environment` | `environment.check` |
| `task_stop`, `task_retry` | `orchestrator`, `task` | `task.stop`, `task.retry` |
| `task_approve` | `orchestrator`, `task`, `repository?`, `passphrase?` | `task.approve` by `operator`: the highest level of the workstation's matrix when the task waits for an approval, else the level of the task. At a remote orchestrator, under the operator account, for `repository` (`owner/name`): the one the view showed, required there |
| `task_lower_level` | `orchestrator`, `task`, `level` | `task.lower-level` |
| `task_review` | `orchestrator`, `task` | `task.review` |
| `workspaces_on_github` | `fresh?` | what GitHub has of the branch of each workspace, by `<environment>/<slug>`: `{branch, pull_request}`, `pull_request` being `null` or `{number, title, state, commit}`: the open one of this branch, else the last one; `state` is `draft`, `open`, `merged` or `closed`, `commit` its last commit (compare it before acting on a merge: a branch may have gone on). No entry for a repository of another forge, or one GitHub refuses; `null` when GitHub is not linked or does not answer. Kept for a minute, unless `fresh` (the operator asks for a reading) or an action was done since |
| `workspace_branch` | `environment`, `slug` | what a pull request of its branch would hold: the fields of `task_publication_recap`, the `subject` of the last commit, `uncommitted` (files that no commit holds; `null`: some, number not known), `workflows` (the commits change `.github/workflows`; `null`: not known) and `pushed` (GitHub has this commit; `null`: it cannot be asked) |
| `workspace_publish` | `environment`, `slug`, `title`, `commit` | for work done by hand, that no task reviewed: the same steps as `task_publish`, from the same temporary repository. `commit` is the one of `workspace_branch`; if the branch has another one, nothing is sent (`publication_moved`). Never from the default branch, `main`, `master` or a `task/` branch (`invalid_state`). Finds a pull request already open; answers with its number |
| `workspace_publication` | `environment`, `slug` | as `task_publication` |
| `task_publication_recap` | `orchestrator`, `task` | what would be sent: repository and whether it is public, branch, base, reviewed commit, counts from `workspace.changes`, and `release_key`: whether this workstation can check the signature of a pinned version |
| `task_publish` | `orchestrator`, `task`, `title`, `commit` | as `spillway task publish`, without a clone; `commit` is the one of the recap, and another reviewed commit is refused (`publication_outdated`); `publication_check_unavailable` is a fault of the workstation, `publication_check_failed` of the work; answers with the number of the pull request |
| `task_publication` | `orchestrator`, `task` | `null`, or `{step, failure}` of the last publication since the application started; `step` is `fetch`, `verify`, `push` or `pull_request`, `failure` is `{code, subject, output[]}` |
| `task_sync` | `orchestrator`, `task` | as `spillway task sync`; answers `{number, state}`. The shell does the same every 10 minutes for the open pull requests |
| `task_done` | `orchestrator`, `task` | as `spillway task done` |
| `task_create` | `orchestrator`, `project`, `title`, `type`, `instructions`, `level`, `agent`, `language?`, `environment?`, `card?` (`id`, `title`, `list`) | `task.create`; answers with the task's id |
| `rule_enable` | `orchestrator`, `project`, `rule`, `environment`, `enabled`, `passphrase?` | `rule.enable`; under the operator account to turn a rule on at a remote orchestrator |
| `trust_change` | `environment`, `repository` (`github.com/owner/repo`), `trusted`, `passphrase?` | `trust.add` or `trust.remove`, under the operator account on a remote environment; the change goes in the journal of the application |
| `approve` | `commands` (`environment`, `project`, `command`, `fingerprint` of each), `passphrase?` | `project.approve`, once per environment; answers `{approved, failed}` |
| `project_move` | `project`, `from`, `to` | as `spillway task move`: `project.export`, `project.import`, `project.assign`, `project.release` |
| `project_regroup` | `project`, `group` (`null`: none) | `repo.move` on every environment that has a clone, moved back when one refuses |
| `group_save` | `name`, `description`, `context` (`owner/repo`, `<forge>/<owner>/<repo>` or null), `create` | `group.set` on every `dev` environment; answers `{environment, error, removed_key}` for each, and fails when none did it. `name_taken` for a new group whose name a group or project has |
| `group_sync` | `environment`, `group`, `context` (as shown) | `repo.prepare`, then `group.sync` once the forge accepts the key; answers the key to add (`page`, `title`, `public_key`, `fingerprint`), or null when done. `values_differ` unless every environment that says something says this context |
| `project_stop` | `orchestrator`, `project`, `stop_tasks` | `project.stop`; `stop_tasks` is what the operator agreed to |
| `orchestrator_start` | none | `spillway-orchestrator serve --attached` on the workstation, after `environment.request-roles` when its program is missing (the role brings it). It ends with the application: nothing works unattended on a workstation (operator decision, 2026-12-26). One that runs already is left as it is |
| `orchestrator_stop` | none | ends the one this application started (`own` in `orchestrators`); `orchestrator_not_ours` for another |
| `project_start` | `orchestrator`, `project` | `project.start` |
| `save_configuration` | `shortcuts_enabled?`, `thresholds?`, `environment_thresholds?`, `shortcuts?`, `welcome?`, `defaults?`, `notifications?`, `ssh_agent?` | client settings; what is not given is kept |
| `mark_read` | `ids`, `read?` (true when absent; false takes the marks off) | the database |

The shell answers four commands itself (`SHELL_COMMANDS`): `desktop` gives `{tray, paused}` (whether
the desktop shows icons, whether alerts are paused), `notification_test` shows a fixed alert,
`quit_shown` says that the question asked before quitting is on the screen, and `quit` (`stop`) ends the application. With `stop`, it first ends its orchestrator, then the sessions
at work or starting on the workstation (`agent.stop`, asked again for 10 s while `busy`); one that cannot be stopped keeps the application open.

An action that removes or stops something is confirmed in the view first. The actor is `operator`.

### Rules and agents

- A rule is defined in the project's `.spillway/rules.toml` ([spec](spec-rules.md)) and is read only
  here: the interface only turns it on or off, per environment.
- An agent is turned on or off in the project's definition, through its repository: the page of a
  project shows the result and its reason, and changes nothing. Without a definition, `defined` is
  false and every agent is active.
- The name of an agent is always a link to its row on the page of its project
  (`#/projects/<project>/agent-<key>`), turned off or not. The row takes the focus.
- A rule whose agent is turned off is flagged. A switch can always be turned off; it cannot be
  turned on where the environment does not answer or lacks the role.

### Commands to approve

What an environment gives is a copy made by the account of its agents: nothing it says about
itself is used.

- `list_environments` gives, for each environment that answers, `approvals`: the commands that
  wait (`project`, `command`, `workspaces`, `fingerprint`), `null` when it does not say. The
  overview, the page of a workspace and the question before its removal use it.
- `approvals` checks each copy as `spillway-env` does, computes the hashes and fingerprints again
  from the contents, and writes out control and text-direction characters. A file without its
  content is in an item only when the environment says why (`omitted`: `binary` or `large`), with
  its SHA-256; a command with any other file without content is in `skipped`.
- `approve` takes only what `approvals` gave last. It first asks every environment of the batch
  what waits now: if one fingerprint is not there any more, `review_changed`, and nothing is
  approved. Then one `project.approve` is sent per environment, with the hashes and without the
  contents. One may refuse after another accepted: `failed` says which and why.
- On a remote environment the call is made as the operator account, `spillway-operator` at the
  same address with the same pinned host key, with the key `~/.ssh/spillway_operator`. `user` and
  `key` of `[approvals]` in `ui.toml` give others. On the workstation, `project.approve` is called
  directly, with the declared actor.
- **The passphrase** is an argument of `approve` and `rule_enable`, kept for that call. `ssh` starts
  the application again as its `SSH_ASKPASS`, which asks for it on a channel that only this account
  can open: a socket in a folder of this account on Linux; on Windows, a named pipe with a random
  name, closed to the other accounts and to the network. The core answers only a child of the `ssh`
  it started, once, and only the question about this key. It is never on disk, in a log, in an
  argument or in the environment of a process. Windows needs its own OpenSSH, 8.4 or later: the
  core checks `ssh -V` first, because an older one would wait on a console that nobody sees. On
  macOS, `ssh_agent` is needed.
- **`ssh_agent`** (`[approvals]`, off by default): the key comes from the agent, no passphrase is
  asked. The view warns before it is turned on.
- What was approved is kept, contents included, in `last_state` (`approved`), to show the changes
  next time. It decides nothing. Without it, or above 1 MiB, the whole content is shown.
- Files are shown as plain text. Added and removed lines are said in words, not by colour alone.
- Turning a rule off never needs the key.

### Workspace, leftover and environment actions

- **No forced removal.** The interface never sends `force`: a worktree with uncommitted changes is
  refused (`worktree_dirty`), and forcing stays on the command line.
- **Restart and relaunch** are `workspace.up` on the same project and branch, offered for a stopped
  or a failed workspace: the contract has no restart command.
- **Open**: the view gives no URL. The core reads it from the environment and opens it only if it
  is a plain `http` or `https` address (printable ASCII, no user part, 2048 bytes at most), as one
  argument of `xdg-open` (Linux), `open` (macOS) or `rundll32` (Windows), without a shell. Refused
  with `no_url` or `invalid_url`. The view offers it for a running workspace.
- **Probe**: the contract probes all routes at once; only the one asked for is returned.
- **Remove an environment**: the entry of the client's list, its pinned key and the last known
  state go; the machine is not contacted and nothing is erased on it. It works on an environment
  that does not answer. `local` and an address without a confirmed key cannot be removed.
- Nothing is offered on an environment that does not answer, except removing it.

### What the screens read

- **SSH fingerprint**: a snapshot carries the confirmed fingerprint of the client's list
  (`fingerprint`, absent for `local` and for an address without one). It is shown as text.
- **Deploy key**: its state is asked when the operator presses "Vérifier la clé", for one
  environment and one repository, and is not stored. Rotation stays on the command line.
- **Workspace screen**: two tabs, "Informations" and "Journaux"; it opens on the logs when the
  start failed or when it is reached by "Journaux". The linked task is the one of the orchestrators
  that answered with that workspace and environment; when one did not answer, that is said instead
  of "none". The contract gives no start steps, so none are shown.

### Tasks and orchestrator

- **Orchestrator screen**: tabs "Tâches", "Projets" and "Processus". Moving a project is in
  "Projets". Stopping the orchestrator of one project has no command and is not offered.
- **Where a task runs** is its `environment` (`local` is the orchestrator's own); `automatic` is
  shown as such until the orchestrator writes the chosen one.
- **Review workspace**: `review.workspace`, else the task's `workspace`, looked up in that
  environment's snapshot for its URL.
- **Card address**: built as `https://trello.com/c/<id>` only when the id is letters and digits.
  The window opens no other window, so the address can be copied; the pull request has no address
  in the contract and is shown as text.
- **Retry**: refused in the view while the task's workspace is known and not running.

### Overview, journal and deploy keys

- **Overview**: links to a new task, and one card per project an orchestrator
  manages, with its place and its tasks by state.
- **Journal**: filters by environment, project, agent, type and severity. A line is an
  attempt, a pass of a rule or an event the workstation observed ("Who records what"). The severity
  of an attempt
  comes from its outcome (`done`, `quota`, else failed), that of a review from its verdict; the
  other attempt lines are information; the view gives the other events theirs. Only `start` names the task, project and agent: the later lines of
  the same id in the same environment take them from it. The link to the task is shown when exactly
  one orchestrator has that task id.
- **Revoked deploy key**: when `key_check` finds a key refused, the client keeps its fingerprint
  (`revoked-keys` in `last_state`) and raises `key-revoked` while the clone keeps that key. A later
  check that accepts it ends it. The client does not check keys on its own, so the alert is only as
  fresh as the last check.

- **Change of group**: the identifier of a project holds its group, so it changes everywhere or
  nowhere. `project_regroup` is refused unless every environment with a clone answers, while the
  project has workspaces (`repo_in_use`), and while an orchestrator manages it (`project_managed`):
  the orchestrator knows it by its old identifier. When one fails, every
  environment already moved is asked to move back; `half_moved` names all those that could not, with
  commas between them. Commands that were approved are to be approved again.

### GitHub settings of a repository

| Command | Arguments | Result |
| --- | --- | --- |
| `github_settings` | `repository` | read on GitHub now, and kept: `{observed_at, access, private, default_branch: {expected, actual}, definition, rulesets, declared, rules}` |
| `github_known` | | the last reading of each repository, by `owner/repo`; GitHub is not asked |
| `github_rule_files` | `repository`, `rules` (names) | names of the files written in the folder of downloads, one per ruleset, to import on GitHub; no file is replaced |
| `github_reviews` | `repository` | read on GitHub now: `{current, defaults, jobs, unread, pending, asked}` |
| `github_reviews_change` | `repository`, `code`, `security` (names of jobs) | `{number, title, url}` of the pull request it opens |
| `github_repository_open` | `repository`, `page`: `settings`, `rules`, `access`, `rule` with its number in `rule`, or `pull` with the number of a pull request in `pull` | nothing; opens that page of GitHub in the browser |
| `agent_mode` | `repository` | `{repository, isolation, image, needs_image, has_up_command, pending, modes}`: the mode on the default branch, the pull request that changes it and is still open (`{number, title, url}` or `null`), and the modes this version provides |
| `agent_mode_change` | `repository`, `isolation`, `image` (optional, pinned by digest) | `{pull_request}`, `null` when the default branch already says so. Never writes the default branch |
| `agent_choices` | `repository` | `{agents: [{key, active, automatic, why, customised}], former, pending, pending_texts}`: the agents on the default branch, whether their definitions are still in `.claude/agents/`, what Spillway would choose (`automatic`), and the open pull requests, of the choice (`{number, title, url}` or `null`) and of the instructions (by agent) |
| `agent_choices_change` | `repository`, `active` (`{key: bool}`) | `{pull_request}`, `null` when nothing changes. An agent left out is not changed |
| `agent_text` | `repository`, `agent` | `{provided, provided_path, project, project_path, elsewhere}`: the text of Spillway (`null` when it is not installed) and the one of the project; `elsewhere` when the definition keeps it outside `.spillway/overlays/` |
| `agent_text_change` | `repository`, `agent`, `read` (what it was written from, optional), `content` (optional) | `{pull_request}`, `null` when nothing changes. Without `content`, the file of the project is deleted |

- `agent_choices_change` and `agent_text_change` open a pull request the way `agent_mode_change` does, with
  the same refusals and one waiting at a time (`change_pending`), for the choice and for each agent. The text
  of Spillway is never written. Instructions are untrusted: refused above 32 KiB (`overlay_too_large`), with
  characters that are not seen (`overlay_hidden`) or a secret (`overlay_secret`, whose subject is the line),
  when they are no longer what was `read` (`overlay_changed`) or when they are kept elsewhere
  (`overlay_elsewhere`). No link is followed, for a file or a parent folder.
- `agent_mode` and `agent_mode_change` are [`spillway project mode`](../docs/en/projects.md#agent-mode):
  `github_not_linked`, `definition_missing`, `definition_refused`, `change_pending` (one at a time),
  `git_failed` (clone or push with the operator's Git access), `git_identity_missing` (neither Git
  nor the local environment says who commits), `git_commit_failed` (the commit on this
  workstation), and `pull_request_failed`
  (the branch is pushed, the request is not opened).
- `definition` is `read`, `missing` or `invalid`; `rulesets` is `read`, `not-in-plan` (a private
  repository on a plan without rulesets) or `refused`. Unless both are `read`, `rules` proves
  nothing and the view never shows it as compliant. `access`: the app is installed on it.
- What is expected comes from the definition on the **default branch on GitHub**, never from a
  workspace: an agent cannot change what it is checked against.
- A rule is `{name, state, target, covers, id, inherited, points}`. `state` is `ok`, `gap` (active
  but different), `off` (not enforced), `missing` or `extra` (not expected). A point is
  `{field, expected, actual, same}`, in the words of the definition; what the definition has no word
  for is under `others`, and is a difference. Neither order nor repetition is one.
- Of the status checks, `reviews` holds the two Spillway requires and is compared; `checks` holds
  those of the project: `expected` is `null` and `same` is `true`, since they are not judged.
- Who may bypass a ruleset is not visible to the app: the view says so instead of concluding.
- `off`, `missing` and `gap` raise `github-rules` in `attention`, for the project, from the last
  reading: `danger` when one protects nothing, else `warning`. The occurrence lasts until all are
  corrected.
- The page of a project reads GitHub when it opens and on request. The overview and the list use the
  last reading.
- **Required reviews**: `current`, `defaults` and `asked` are `{code, security}`. `jobs` holds
  `{name, files, reason}`, one per check that the workflows of `.github/workflows` report, on the
  default branch; the jobs of a called workflow of the same repository are named `caller / job`.
  `reason` is `null` when the check can be required, else `variable` (its name is known only when it
  runs), `not-on-pull-requests`, `some-pull-requests` (a filter of paths or of types), `twice` (two
  jobs report that name), `elsewhere` (a workflow of another repository) or `name` (refused by the
  definition). `unread` names the files whose jobs are missing: unusable, nested too deep (aliases
  included), above 256 KB, 60 files or 500,000 values in all. Any reading that fails makes the command fail: a job is never missing unsaid. Not judged:
  the `branches` filters and the `if` of a job. A CI outside GitHub Actions is not listed.
- `github_reviews_change` reads the CI again and refuses a job that cannot be required
  (`review_job_refused`), then opens a pull request on the definition, with the Git access of the
  workstation (`git_failed`, `git_identity_missing`, `git_commit_failed`, `pull_request_failed` and `definition_refused`,
  as for `agent_mode_change`). One waits at a time (`change_pending`, whose subject is `#<number>`). `pending` is
  the one that waits, and `asked` what it asks for. The names of the jobs, which come from the
  repository, are left out of the title and the body.
- No ruleset is ever written: corrections are made on GitHub, by the operator.
- Refusals: `github_not_linked`, `no_access` (GitHub hides the repository from the app),
  `invalid_request`, and `failed` when GitHub does not answer. A failure keeps the last reading.

### Configuration

- **Rubrics**: GitHub, providers, approvals, versions, limits, alert thresholds, notifications and keys, one shown at a time
  (`#/configuration/<rubric>`).
- **Limits**: `environment_limit` asks `environment.request-limit`. The workstation applies it at
  once and refuses less than its workspaces; a remote environment leaves it pending for its root
  service and refuses what is above its ceiling. Workspaces on the workstation go from 1 to 16, as
  on the command line.
- **Roles, runner, identity**: `environment_roles` and `environment_runner` follow the same two
  ways: applied at once on the workstation, a request for the root service elsewhere. Every refusal
  is the environment's. The application cannot read what the root service later does with a pending
  request: the next reading of the environment shows it. `identity_setup` sends the addresses to
  the environment only: they are not kept, and are cut out of an error that repeats them.
- **Thresholds of an environment**: `environment_thresholds` in `ui.toml`, per name, `cpu` and
  `memory` each optional; what is absent follows the global one. It replaces the whole table, is
  written only when not empty, and goes with the environment when it is removed. A client of an
  earlier version refuses a `ui.toml` that has it.

### Alerts, icon and background

- **Watch**: 10 seconds after the start, then every 2 minutes, and when a setting changes. It
  connects to every environment, so it stops when every alert and the icon are off.
- **Icon**: its menu has the version, the state ("N tâches en cours · M à traiter"), "Ouvrir
  Spillway", the pause and "Quitter". The pause lasts until the application ends.
- **Closing the window** hides it when the background and the icon are on, the icon is there **and
  the desktop shows icons at that moment**; in any other case it quits, so that the application is
  never out of reach. On Linux, that is asked to `org.kde.StatusNotifierWatcher` (500 ms at most):
  GNOME has none without an extension. The two switches are then disabled, with the reason. If the
  area goes while the window is hidden, the window comes back at the next watch.
- **Quitting** (the window or the icon's menu) while a task is under way shows the window and sends
  it the event `quitting` with the titles of these tasks: the view asks whether to let them finish or to
  stop them. While the application's own orchestrator runs, a task is under way from its creation to its
  end (operator decision, 2026-12-31), its agent started or not and on any environment, unless it waits
  for the operator (`approval`, `operator`, `publication`) or its project is stopped. Without that
  orchestrator, only a task whose agent has a session on the workstation (`agent.show`) counts. Nothing
  is asked for an orchestrator started elsewhere, or when the tasks cannot be read.
  A view that does not say within 3 seconds that it shows the question (`quit_shown`) does not hold
  the application: it quits.
- **On Linux**, every alert goes through one D-Bus connection, kept for the life of the application:
  GNOME takes away the alerts of a connection that closes. The icon is built once, then hidden and
  shown: the library refuses a second one of the same name.
- **One instance**: launching the application again shows the window of the one that runs.
- **Coming back** to the window reads again at once when the last reading is over 30 seconds old.
- On Windows, the application declares its name for the current account
  (`HKCU\Software\Classes\AppUserModelId`): the system drops the alerts of an unknown application.

### The application shell

- **Back and breadcrumb**: "Retour" goes one screen back inside the window, and is shown only when
  one is behind. A detail screen, and a screen outside the sections, names the section it belongs to.
- **Status bar**: the environments, the tasks and the client's version.
- **Sidebar**: the current section has the neon rail; it lights up on arrival unless reduced motion
  is asked. At 1000 px and under, only the icons are shown; their names stay accessible.
  Folded by hand, it is found folded at the next start: the view keeps that choice on the workstation.
- **Bell**: the number of unread notifications, and the five latest unread ones.
- **Notifications**: unread or all, each with its time, its severity in words, a link and a button that
  marks it read or unread. The button keeps the focus; when its row leaves the unread list, the next
  one takes it. An environment that did not answer is named.
- **Messages**: what an action did is said for 4.5 seconds. A failure stays where the action is; if
  its screen was left, it is alerted for 9 seconds. A message can be closed, and stays while the
  pointer or the focus is on it.
- **Keys**: `t` new task, `?` Configuration > Raccourcis clavier, `/` and
  `Ctrl K` the palette. The configuration changes all but `Ctrl K`. A default already given to
  another action by the operator leaves its own action without a key.
- **First launch**: the screen opens in place of the overview when the client starts with no
  project, no environment besides `local`, and `welcome.closed` false. It opens at `welcome.step`, the
  step it was left at; with one, environments may have been added since. Each step not done can be
  skipped and resumed; finishing sets `closed`. A first project is offered once an environment can
  take it (reachable, role `dev`) and a GitHub account is linked, else the reason is given. The
  overview leads back to it while there is no project or no environment besides `local`.

### How the core answers

- The gate of an action: the name is in the client's list, and `version` answers now with a shared
  contract (for a task, the orchestrator's `version` too). What was collected earlier never opens
  it. Reads of one environment pass the same gate, unless the curve is already in memory.
- `list_environments`, `attention`, `projects`, `tasks` and the other commands that need every
  environment share one collection for 5 seconds; an action drops it.
- `local_now` asks the workstation only, whatever the age of that collection, and drops it when a
  workspace or the state of a task differs. The view asks it every 5 seconds while it is visible and
  no action runs, shows the progress of the tasks, and reads everything again when more than that
  moved.
- A command that reads every environment also runs `environment.check`: it only reports.
- An environment that does not answer shows the last known state. One that answers shows nothing
  old: what it did not say is unknown.
- An orchestrator that does not answer keeps the first-seen times of its tasks' notifications.
- At most 500 tasks are read per orchestrator; beyond, it is named in `missing`.
- Settings of the interface: `ui.toml` next to `environments.toml` (`shortcuts_enabled`,
  `[thresholds]`, `[shortcuts]`, `[welcome]`, `[notifications]`, `[approvals]`). A threshold is from 1 to 100. A key is one character:
  a letter after `g`, or a letter other than `g`, `/` or `?` for `palette`, `workspace-new`
  (an action that is gone, still accepted from an older file), `task-new`, `help` and `context-help`; none is
  used twice. `[welcome]` has `closed` (boolean) and `skipped`
  (among `environment`, `github`, `project`), and `step` (one of them) until it is closed; it is written only once it differs from the default, as
  `[notifications]` is, so that a client without it still reads the file.
- A provider that was not tested has `responds: null`.
- The orchestrator is called as `spillway-orchestrator version|rpc`, locally or over SSH with the
  same options and pinned host key as `spillway-env`.

## Setting up: environment, GitHub link, project

The same actions as `spillway env add`, `spillway github link|unlink|repos` and `spillway project
create|deploy`. Their logic is in the `spillway` library. Linking, adding and deploying call the
same functions as the command line, so they refuse the same things; `spillway github repos` still
lists with its own code, over the same calls.

| Command | Arguments | Result |
| --- | --- | --- |
| `environment_probe` | `name`, `address` | `{name, address, target: {user, server, port}, fingerprint, version, blocked}`; nothing is kept. `target` is what `ssh -G` says of the address |
| `environment_add` | `name`, `address`, `fingerprint` | the same, once added |
| `github_status` | | `{login}`; `null` when not linked. Asks GitHub: `github_unreachable` when it does not answer, `github_link_lost` when it no longer accepts or renews the link |
| `github_app` | | `{client_id, from_variable}`; `client_id` is `null` when none is set; `from_variable`: it comes from `SPILLWAY_GITHUB_CLIENT_ID`, which wins over the saved one |
| `github_app_check` | `client_id` | the same, once GitHub knows the app and its device flow is on; saved in `github.toml`, next to `environments.toml` |
| `github_page` | `page`: `new-app`, `device`, `apps`, `installations`, `permissions`, `ssh-key`, or `deploy-key` with a `repository` | nothing; opens that page of GitHub in the browser. `new-app` is the form for a new app, already filled in; `permissions` is the list of apps when the app is installed nowhere, since its name is then unknown |
| `github_access` | | `[{account, repositories, all, suspended, missing, creates}]`: where the app is installed. `missing` holds permissions in the words of GitHub's API; `creates` is `null` when GitHub does not say whether the app may create repositories |
| `documentation_open` | `language` (`en` or `fr`), `page` (`guide/start`), `part?` (a heading) | nothing; opens that page of the online documentation in the browser. The address of the site is in the core only |
| `github_link_start` | | `{code, page, interval}` |
| `github_link_poll` | | `{login}`; `null` while GitHub waits for the code |
| `github_unlink` | | nothing; erases the tokens and drops a link waiting for its code |
| `github_repositories` | `page` (from 1) | `{repositories: [{repository, private, spillway}], more, installed}` |
| `github_owners` | | `[{account, organization}]`: the linked account, then the organisations the app is installed on |
| `github_page` | `page`, `repository?` | nothing; opens in the browser `deploy-key` (with `repository`), `ssh-key`, `installations` or `permissions`; the address is made here, never given by the view |
| `github_trust` | | nothing; adds the host keys GitHub publishes (`/meta`, over HTTPS) to `~/.ssh/known_hosts` |
| `workstation_key` | | `{public_key}`: the first of `id_ed25519.pub`, `id_ecdsa.pub` and `id_rsa.pub` in `~/.ssh`, or `null` |
| `workstation_key_create` | `passphrase?` | `{public_key}` of a new `~/.ssh/id_ed25519`; `key_exists`, `key_not_written`, `key_no_passphrase` |
| `workstation_key_open` | `passphrase` | nothing; keeps the passphrase of the key that GitHub waits for; `key_passphrase`, `key_no_passphrase` |
| `workstation_key_recover` | `passphrase?` | `{public_key}`, written next to the private key that lacks it; `key_passphrase`, `key_not_written` |
| `project_check` | `check`, `environment`, and `repository` or `name`, `owner?` | `{passed}`; changes nothing (below) |
| `project_tool_install` | | nothing; installs `spillway-project` of this version for the account |
| `deployments` | | `[{repository, environment, next}]`, `next` being `adopt`, `key`, `clone`, `workspace` or `done` |
| `project_create` | `environment`, `name`, `owner?`, `public`, `brief?` | `{repository, environment, next, notes}`; creates the repository once every check passes, runs no step. `brief`: with the definition of its brief, which needs `owner` |
| `project_deploy` | `environment`, `repository` (`owner/repo`) | the same, for an existing repository or a deployment that stopped; runs no step |
| `project_step` | `environment`, `repository` | `{repository, environment, next, key, url, undecided, notes}`; runs the next step only |
| `project_assign` | `environment`, `repository` | `{orchestrator, already}`; gives a deployed project to `defaults.orchestrator`, the workstation when empty (`project.assign`). `already`: an orchestrator managed a project of this name, nothing changed. `orchestrator` is `null` when the workstation has none and no other was chosen |
| `project_abandon` | `environment`, `repository` | nothing; takes the deployment off the list |
| `briefs` | | `[{repository, environment, public, step}]`: the creations set aside |
| `brief_start` | `repository`, `environment`, `public` | a reading (below); describes a project before its repository is created, or goes on |
| `brief_open` | `repository` | a reading; goes on with a brief, or starts one from the definition on GitHub |
| `brief_save` | `repository`, `content: {step, copied, idea, answer, decisions}` | a reading; keeps what was typed |
| `brief_drop` | `repository` | `{dropped}`; erases the brief from this workstation |
| `brief_propose` | `repository` | `{number, title, url}` of the pull request that writes or completes the definition |
| `project_definition` | `repository` | `{defined, left, pending}`: whether the default branch has a definition, the points it leaves open, and the pull request that waits |

A repository page holds 30, last pushed first, those the app has access to. `spillway` says whether
its default branch has `.spillway/`; it is `null` when GitHub did not say, never taken for no.

### Checks before a project

`project_check` looks at one thing; the view asks for them in this order and stops at the first that
fails. `project_create` runs them all again before it creates the repository. `passed` is `good`,
`unsure` (good as far as can be known before trying) or `not_needed` (the repository has
`.spillway/lock.toml` already). An error has the `subject` it is about, when there is one.

| `check` | Holds when | Codes |
| --- | --- | --- |
| `tools` | `git` and `ssh` run; `spillway-project` is found at this version | `program_missing`, `program_version`, `program_unsafe` |
| `release` | the release of this version is published, and signed when this workstation has the release key (else `unsure`) | `release_missing`, `release_unreachable`, `release_signature` |
| `git` | `git ls-remote` reaches GitHub with the operator's key; a repository not found is an accepted key. Then Git can sign a commit for this repository, with its own name or the one of `identity.show` for the operator | `git_key_missing`, `git_key_locked`, `git_key_no_public`, `git_key_refused`, `git_host_unknown`, `git_host_changed`, `git_failed`, `git_identity_missing` |
| `permission`, new | the app is installed on the owner and may create a repository (`unsure` when GitHub does not list the permission), and the name is free | `app_not_installed`, `app_cannot_create`, `repository_exists` |
| `permission`, existing | the app sees the repository and the account administers it | `repository_hidden`, `repository_not_administered` |
| `environment` | it answers, shares a contract and has room for a workspace | `unreachable`, `incompatible_contract`, `environment_full` |

### SSH key of the workstation

Decided on 2026-12-26: the passphrase is optional, with a warning in words of what a key without one
allows. With one, it is asked once each time the application is opened.

- **What is missing** is told only when GitHub refuses the workstation. `git_key_locked`: GitHub
  accepted the public key, and `ssh` asked for the passphrase in vain. Otherwise `git_key_missing`
  and `git_key_no_public` are told from the files that `ssh -G` names for GitHub and the usual ones;
  a key held by an agent is neither. The `subject` is the file of the key.
- **Creation**: `ssh-keygen` makes an ed25519 key in a closed folder inside `~/.ssh` (`0700` if it is
  created), and the files are then linked to their place: a link never replaces a file, even one that
  appeared meanwhile. The comment is `spillway`, not the account and the machine. A passphrase takes 12
  characters at least. The key is kept only if it cannot be read without the passphrase that was
  asked.
- **The passphrase** goes through the same channel as the one of the operator key, never in an
  argument: `ssh-keygen -N` is used for "none" only. It is kept in the memory of the core, for one
  key, until the process ends. For `git`, which starts `ssh`, the question is answered if it comes
  from a process below the `git` that was started.
- Any step of a deployment may answer `git_key_locked`, for one resumed after a restart, and so do
  the commands that push a change of the definition: `github_reviews_change`, the mode of the agents,
  their choice, their instructions and the brief of an existing project. The view asks for the passphrase there, then tries again.
- No private key reaches the view, nor is it read by the core.

### Address of a new environment

`server` or `user@server`, each part made of letters, digits, `.`, `_` and `-`, and not starting with
`-`: `ssh` completes the rest from its configuration. The address is one argument of `ssh`, after `--`,
never given to a shell. The view checks the format before it sends anything.

### Links to a web page

The window opens no other window. A link of the view (`target="_blank"`) is handed to the browser of
the workstation instead, by the shell (`follow_link`), and only if it is a plain web address by the
rule of `workspace_open`: `http` or `https`, a host, printable ASCII without quoting characters, no
user part, 2048 bytes at most. The view has the same rule (`webLink`) and shows any other address as
text. A link that could not be opened is said by an alert of the system.

### Host key of a new environment

1. `environment_probe` connects, records the key the machine presents in a file of its own,
   reads its fingerprint and removes the file. Nothing is added.
2. The view shows the target, the fingerprint and how to read it on the machine. The add button works only once
   the operator ticks that it is the key of that machine.
3. `environment_add` takes the confirmed fingerprint, connects again and pins the key that
   connection recorded, only if its fingerprint is the confirmed one. A key that changed in between
   is refused (`fingerprint_changed`) and nothing is added. There is no way to add without a
   fingerprint.
4. Every later connection requires the pinned key (`StrictHostKeyChecking=yes`): a changed key is
   refused.

SSH authentication is by key only (`BatchMode=yes`, `PreferredAuthentications=publickey`). The view
has no password or passphrase field.

The first connection to an unconfirmed machine does authenticate and ask for `version`, as
`spillway env add` does: nothing else is sent, and nothing of the workstation is forwarded.

### Refusals

| Command | Refused when | Code |
| --- | --- | --- |
| `approve` | a command is not what `approvals` gave, or does not wait any more | `review_changed` |
| `approve`, `rule_enable` | a passphrase is needed and was not given | `passphrase_required` |
| | it does not open the key | `passphrase_refused` |
| | no key, not accepted by the environment, or no way to ask for its passphrase | `operator_key` |
| `environment_probe`, `environment_add` | malformed name or address, or the name `local` | `invalid_request` |
| | the name is already used | `name_taken` |
| | no `ssh` on the workstation, or it cannot read its configuration | `ssh_missing`, `ssh_config` |
| | no machine has this name | `server_unknown` |
| | no connection, or no answer within the limits | `unreachable` |
| | the machine answered and refused the key | `ssh_key_refused` |
| | it answered without `spillway-env` (status 127), with the Bash one, or with something else | `spillway_env_missing`, `legacy_spillway_env`, `unexpected_answer` |
| `environment_add` | the machine presents another key than the confirmed one | `fingerprint_changed` |
| any command to an environment | as above when it gives no answer, and: the machine presents another key than the pinned one | `server_unknown`, `unreachable`, `ssh_key_refused`, `spillway_env_missing`, `legacy_spillway_env`, `unexpected_answer`, `host_key_changed` |
| | this workstation has no `spillway-env`. If it never answered, its `status` is `absent`, not `stale`: shown as "Non installé", it is not an issue | `not_installed` |
| `environment_roles` | no role, or one a remote environment cannot have | `invalid_request` |
| `github_app_check` | malformed client id | `invalid_request` |
| | GitHub does not know it | `unknown_client_id` |
| | the device flow of the app is off | `device_flow_disabled` |
| `github_link_start` | no GitHub App is set | `no_github_app` |
| | no system keychain, or one that is locked or refuses to store (tried with an entry of its own, before any code is asked for) | `keychain_missing`, `keychain_unavailable` |
| `github_link_poll` | no link was started | `no_link_pending` |
| | refused on GitHub: the link is to be started again, as for the next two | `link_refused` |
| | the code expired | `code_expired` |
| | GitHub fails | `failed` |
| | the keychain fails | as for `github_link_start` |
| `github_access` | not linked, or GitHub does not answer | `failed` |
| `project_create`, `project_deploy`, `project_step`, `project_abandon` | malformed owner, name or repository; unknown environment (not for `project_abandon`); no such deployment, or none with a step left | `invalid_request` |
| | the environment does not answer or shares no contract (not for `project_abandon`) | `unreachable`, `incompatible_contract` |
| | the same repository is already being deployed by this application | `already_running` |
| `project_create` | not linked, no right to create, name taken | `failed` |
| | a check fails | the code of the check |
| `project_step` | no access, no administration right, protected branch | `repository_hidden`, `repository_not_administered`, `branch_protected` |
| | `spillway-project init` refuses, at the step `adopt`. The `subject` names the files, when it knows them | `binary_checksum_mismatch`, `path_conflict`, `submodule_present`, `io_error`, `release_unreachable`, `release_signature`, `release_no_program` |
| | not linked, any other failed step | `failed`, the code of a check, or the environment's code |
| `project_assign` | the environment has no clone of the repository | `unknown_project` |
| | the chosen environment no longer has the role `orchestrator`; it is remote and the clone is on `local`; it does not know the environment. The `subject` names it | `orchestrator_missing`, `orchestrator_elsewhere`, `orchestrator_unconfigured` |
| | another orchestrator, or an environment never read, does not answer: it may manage the project | `orchestrator_silent`, with its name as `subject` |
| `project_create` with `brief` | the brief gives no valid definition: nothing is created | `brief_unfinished`, `definition_refused` |
| `brief_start`, `brief_open`, `brief_save`, `brief_propose`, `project_definition` | malformed repository, or no such brief | `invalid_request` |
| `brief_save` | a starting text over 64 KiB | `brief_too_large` |
| `brief_open`, `project_definition` | not linked | `failed` |
| | a definition that is not valid | `definition_refused` |
| `brief_propose` | the brief is not finished, or decides nothing | `brief_unfinished`, `nothing_decided` |
| | the definition changed on GitHub since the brief was opened | `definition_changed` |
| | such a pull request is already open | `change_pending` |
| | the same repository is being deployed or changed by this application | `already_running` |
| `project_tool_install` | no such release, a download that is not the published file, no program for this system | the codes of `release`, `release_no_program` |
| `github_unlink` | the keychain is missing, is locked, cannot be reached or does not erase | `keychain_missing`, `keychain_unavailable` |
| any command that needs the link | the keychain is missing, or is locked with a link in it | `keychain_missing`, `keychain_unavailable` |
| `github_repositories` | not linked, or GitHub does not answer | `failed` |

An incompatible environment can be added: `blocked` says why, and every action on it stays refused.

### The account setup

Four steps, one at a time over the window: create the app, give its client id, link the account,
install the app. Nothing is kept of the progress: each step is known by asking (`github_app`,
`github_status`, `github_access`), so the setup is taken up again at the first step that does not
hold. Creating the app is the one step the operator confirms, since GitHub gives no way to see it
before the client id. While the app is being installed, `github_access` is asked after 1, 2, 3, 4,
then every 5 seconds, only while that step is shown and for 15 minutes at most. After that the
operator asks again with a button.

### The GitHub token

It stays in the client's existing store, the system keychain. No command returns it, the device code
(which would fetch it) stays in the core, and neither is in a log or an error. The view gets the
login, the user code and the page. The keychain is `secret-tool` on Linux, the login keychain on macOS
and Credential Manager on Windows. Without one, the link is refused.

### Deployment

The steps are those of `spillway project deploy`, on the same list of deployments. `project_step`
runs the recorded next step and advances only if it succeeds:

| Step | Does |
| --- | --- |
| `adopt` | checks the administration right, then `spillway-project init`, unless already adopted |
| `key` | checks the right again, then `repo.prepare`; stays the next step until GitHub accepts the key |
| `clone` | `repo.clone`; with a key that cannot write, stays the next step and gives the `key` to add again |
| `workspace` | finds the clone with `repo.list`, then `workspace.up`; passed when a field of `workspace` is still `to-be-decided` in the definition: the deployment is done, and `undecided` names the fields |

The view shows one state per step (to do, running, done, failed, key to add) and calls
`project_step` until the deployment is done, a step fails or the key is to be added. A failed step is
retried alone, without running the earlier ones again, and the next ones follow. Once the operator
opened the page of GitHub, the view runs the step again every few seconds for a few minutes. A
deployment that stopped is resumed where it stopped; one that is finished is deployed again from
`adopt`. Leaving the screen lets the running step finish and starts no other.

Once the deployment is done, the view calls `project_assign`. It is no step: when it fails, the
deployment stays done, and the view says why and offers to try again. No rule is enabled by it.

Abandoning removes the deployment from the list and nothing else: the repository, the adoption, the
deploy key, the clone and the environment are left as they are. `adopt` runs `git` from the
workstation's `PATH`, and the `spillway-project` that `tools` found. The first workspace is on the branch
`first-workspace`.

The form of a new project is also reached from the page of a project with a clone on GitHub, the
repository filled in. Unlinking is in the GitHub section of the configuration, confirmed first; the
view then says how to revoke the access on GitHub.

### Describing a project

The brief of [`spec-project-brief.md`](spec-project-brief.md), in five steps: the idea, the prompt, the
answer of the model, the points to decide, the agents deduced. No model is called. A new project is
described after its checks and before its repository is created; the definition and the starting
prompt then go in the commit that adopts Spillway. A project without a definition, or whose
definition leaves points open, is described from its page and gets a **pull request** (decided
2026-12-26); only the last two steps are shown when it has a definition.

A reading is the content, and what the core draws from it: `whole` (all five steps), `suspicious` (lines
of the idea), `prompt` (to copy, with the idea), `problems` and `correction` (of the answer), `defined`,
`points`, `refused`, `left`, `agents` and `commands`. `step` is never past what is done.

- **On the workstation only.** Briefs are in `briefs.json`, in the state folder of the client,
  readable by its account alone. Nothing is sent before the repository is created or the pull
  request opened. The brief is erased once its files are pushed.
- **Secrets.** All that was typed is searched as it was typed, before it is written: the idea, the whole
  answer (also around its JSON, and the name and address that are replaced), every decision, even set
  aside or left without a point. A text that seems to hold a secret is not written, not even there: `kept` is
  `false`, and the view says so when it is left. A definition with such a value is refused.
- **The answer of the model** is data: bounded, validated by the schema, shown as text, never run. Every
  command it declares is listed before the end, and its first run asks for an approval.
- **The pull request** is made in a temporary clone, on a branch of its own, with the operator's Git
  access. Only the definition and the starting prompt are committed, never through a link. A
  definition that changed since the brief was opened is not written over.
- **Accessibility.** Each step takes the focus on its title. The result of a check is announced, and
  an error is tied to its field. A prompt that cannot be copied is unfolded to be selected.

Everything an environment or GitHub says (fingerprint, key, messages, notes) is shown as text only.

## Not here

The data core has no SSH transport and makes no query: the command layer does, with the client's
transport. The view and the Tauri shell are elsewhere. Purging the database is not wired yet. Adding an environment, GitHub and projects are described
above; approving the commands of a project (`project.approve`), the rotation of a deploy key
(`spillway project key --rotate`) and forced removals stay on the command line.
