# Spec: the orchestrator (tasks, rules, processes)

Date: 2026-12-22. Status: **accepted** by the operator on 2026-12-23 (see
[Operator decisions](#operator-decisions-of-2026-12-23)). Area: crate `crates/spillway-orchestrator/`; scope
`orchestrator`. Related: [`spec-model-routing.md`](spec-model-routing.md),
[`spec-runq.md`](spec-runq.md), [`spec-project-definition.md`](spec-project-definition.md), the
`spillway-env` contract, the agent catalogue (`spec-agent-catalogue.md`).

## Why

The `spillway-env` contract leaves the task protocol out, and the validated interface (screens
Overview, Orchestrator, Rules) needs it. This spec says what the orchestrator does, what it keeps
and what it exposes.

Decisions it implements and does not reopen:

- The orchestrator runs on the workstation or as a service on a remote environment, set per
  project; one active per project; only on an environment with the role `orchestrator`; it sends
  tasks only to `dev` environments.
- One agent per workspace; `MAX_WORKSPACES` is also the limit of parallel agents.
- Levels 1 to 5 and `routing pick`; the highest level needs an approval except by default of a
  project or a role; every attempt goes to `spillway-log`.
- A workspace whose pull request is merged is removed, never with `force`.
- Only the workstation pushes (2026-12-21), and the forge token stays there. Dev environments
  do not push.
- An interrupted operation is not resumed automatically.

The binary is a deterministic program: it calls no model itself. Models are used by the agent
sessions it starts, `project-lead` included.

## Architecture

```
workstation (client) --rpc--> orchestrator --spillway-env rpc--> dev environments --> agent session
        |                          |                                   |
        | forge: push, PR          | routing.toml, journal             | runq --> runner
```

- `spillway-orchestrator serve`: one long-running process per environment (user service, never
  root), for all the projects assigned to it.
- `spillway-orchestrator rpc`: one JSON request on stdin, one JSON result line, same envelope,
  `contract` field, error and exit conventions as `spillway-env rpc` (section 2 and 3 of its
  contract). Local call, or SSH for a remote orchestrator. `spillway-orchestrator version` is
  frozen in the same way.
- `serve` is the only writer of the state; `rpc` hands mutations to it over a local socket (mode
  600) and reads the state files directly.

## What it needs from `spillway-env` (additions to the contract)

The contract has no way to run an agent. These commands are added to it; they are additive (the
contract number does not move):

| Command | Class | Behaviour |
| --- | --- | --- |
| `agent.start` | M | `slug`, `role`, `provider`, `model`, `brief` (text, 64 KiB at most), `attempt`, `timeout_seconds`, `top_level` (optional: the task is at the level the operator validates). Starts a detached session in the workspace's worktree. `busy` if one is alive there. `not_configured` when the project's definition (at the default base branch or in the worktree) cannot be read, or asks for `agents.isolation = "sandbox"` or `"container"` on an environment that lacks what that mode needs: never a fallback to the environment. `not_permitted` for a standard agent where [isolation is required](spec-hostile-agent.md#when-isolation-is-required). |
| `agent.show` | R | `state` (`running`, `exited`), `exit_code`, `started_at`, `finished_at`, `tokens_in`, `tokens_out` (null when unknown), `outcome` (`done`, `gave-up`, `quota`, `error`). |
| `agent.stop` | M | `slug`. Stops the session's process group. |
| `agent.logs` | R | `slug`, `tail?`: raw lines, untrusted. |
| `workspace.changes` | R | `slug`, `base`: commit, clean or not, number of commits after `base`, files with added and removed lines. |
| `provider.check` | R | per provider: `configured`, `responds` (tested only with `test: true`, and only that of `provider` when given), `quota` and `note` as `providers.toml` writes them. |
| `provider.show` | R | `look_for?` (programs to find, never run): the file and whether the caller may have it changed (`editable`), the agent account, `domains`, the folder of the keys, the providers as written, `found`. No key, ever. |
| `provider.set` | W | `provider`, `command`, `test?`, `models?`, `quota?`, `note?`, `container?`, `domains?`, `dry_run?`: the exact `section`, and the new `egress` text when it changes. Written by the operator on a local environment only; `dry_run` is open on a remote one, where root writes. |
| `provider.set-key` | W | `provider`, `key`: written to a file of the account alone (local environment, operator). The key is not in the call journal. |
| `provider.remove` | W | `provider`: with the key `provider.set-key` wrote (local environment, operator). |

The command that runs a provider's agent is read from the dev environment's own configuration
(an argv per provider, never a shell). `agent.start` takes **no argv and no environment
variable**: the orchestrator chooses among what the operator configured there. Provider keys stay
in that environment's secret store.

The session keeps running if the orchestrator or the connection stops, and its result is read
back with `agent.show`.

## Tasks

### Fields

| Field | Source |
| --- | --- |
| `id` | the orchestrator: UTC time and random part, as journal identifiers |
| `title`, `project`, `type`, `instructions` | `task.create` |
| `level`, `agent`, `language` | `task.create` (the brief writer); `language` defaults to the project's only one |
| `lane` | from the step: `agent`; a whole-diff review may be `single` |
| `state`, `waiting_reason`, `error` | the orchestrator |
| `model` | `routing pick`, per attempt |
| `environment`, `branch`, `workspace` | chosen at start |
| `created_at`, `started_at` | the orchestrator |
| `progress` | the orchestrator: fixed steps done and current step |
| `log` | the orchestrator's own events, plus `agent.logs` on demand |
| `result` | `workspace.changes` (files, lines); test results from the runs |
| `attempts[]` | number, agent, model, level, tests, outcome, journal identifier |
| `pull_request` | number, title, state: sent by the workstation |
| `card` | identifier, title, list: given by the client (`task.create` or `task.link`) |
| `review` | reviewer model, state, remarks, workspace |

The orchestrator holds no forge or card-board token: what comes from them is sent by the client.

`progress` comes from the steps the orchestrator sees finish (prepare, work, tests, review,
publish), as a percentage of those steps. What an agent claims about its progress is never used.

### States

| State | Meaning | Waiting reasons |
| --- | --- | --- |
| `waiting` | not started, or between attempts | `approval`, `no_environment`, `limit`, `no_model`, `runner`, `operator` |
| `running` | an agent or a run is active | `environment_unreachable` |
| `review` | work finished, being reviewed or waiting to be published | `reviewer`, `publication` |
| `done` | pull request merged, or closed as done by the operator | |
| `failed` | stopped by the operator, too many attempts, or an error | |

Transitions: `waiting -> running -> review -> done`; `running|review -> waiting` (new attempt);
any non-final state `-> failed`; `failed -> waiting` only by `task.retry`.

### Levels and models

- The level (1 to 5) comes from the brief and is never changed by the orchestrator: it is passed
  as is to `pick`, with `--failures`. Only the operator changes it, and only downwards, on a
  task that waits for an approval (`task.lower-level`).
- `pick` is the library call behind `spillway-orchestrator routing pick`, with the matrix of this
  machine (the operator's copy).
- Approval needed (exit 5): the task waits with `approval`. `task.approve` (operator) runs
  `spillway-log approve` **on the orchestrator's machine**, for the task and its repository, and
  keeps the identifier for every later attempt of the task (decision of 2026-12-23). On a remote
  environment the operator account gives it instead, with the repository, in the folder that holds
  its approvals (`levels.json`): `serve` only reads it, and nothing else approves. `pick` and
  `start` then receive `--repo` with it.
- No model (exit 4): `no_model`, tried again when a cool-down ends or the matrix changes.
- **Exclusions** passed to `pick`: models that ended this task with `quota`, and models in
  cool-down (after a quota or provider error, 1 hour by default).
- A **failure** is red tests, a refused review or a session that ends with `gave-up` (decision of
  2026-12-23). `quota` and `error` are not failures. The cap of attempts and the approval of the
  top level apply to all of them alike.
- At most 6 attempts per task by default, adjustable per project, then `failed`
  (`too_many_attempts`): without a cap, a task of a project at the highest level by default
  would retry without end.
- The reviewer is never the author's model (added to its exclusions).

### Journal

The orchestrator is the session wrapper, so it writes **all** of a task's journal on its own
machine: `approve`, `start`, `finish`, `review`. So `pick` and `start` read the same approvals,
and an agent on a dev environment cannot write its own figures. The weekly review collects this
journal like any other.

| Call | When | Values |
| --- | --- | --- |
| `start` | before `agent.start` | task, repo, type, level, model, agent, language, lane, picked-by (from `pick`), project, escalated-from, approval |
| `finish` | session ended and tests known | outcome, tests-first-pass, attempts, escalated (yes when this failure makes the next pick go up), tokens or `unknown` |
| `review` | each review round | verdict, reviewer |

A journal that cannot be written **stops the task** (`failed`, `journal_unavailable`): an attempt
that is not recorded must not run. This differs from `spillway-env`, where the journal never
blocks a command.

### One attempt, step by step

1. Check: agent active in the catalogue, approval if needed, a free dev environment, a model.
2. `workspace.up` (actor `orchestrator`) on the task's branch. `command_not_approved` and
   `posture_violation` are shown as they are and leave the task waiting for the operator.
3. `log start`, then `agent.start` with the brief.
4. Poll `agent.show`. A time limit per session (2 hours by default, adjustable per project) ends
   it with `agent.stop`.
5. Tests: the project's declared test commands run through the runner queue from the workspace
   (first run approved by the operator, as for any declared command). Runner unreachable (69):
   wait, not a failure. They are started with `workspace.tests-start` and read with
   `workspace.tests-show`; while they wait, the task is `waiting` (`runner` or `operator`) with
   its attempt open. A task whose project declares tests never reaches publication without them
   passing.
6. `log finish`. Red: new attempt by `fixer`, or `waiting` if nothing can be picked.
7. Review: a `review-code` session **in the same workspace**, after the author's has ended, then
   `review-security` when the project has it active. It reads agent definitions and overlays from
   the base branch. `log review`. Refused: new attempt.
8. Accepted: `workspace.up` again on the same branch, since an application may read its files only
   when it starts, then `review` / `publication`. Not earlier: tests and reviewers use the same
   worktree, and a workspace that failed to start takes no session. The approval of the command is
   checked as for any `up`. `busy` or no answer: asked again. Any other refusal is written in the
   task's log and on the workspace, and the task goes on to `publication`: no work is lost.
9. Pull request merged: `workspace.down` without `force`; `worktree_dirty` is reported to the
   operator and the workspace stays.

### Publication

A step of its own, because only the workstation pushes (2026-12-21). The workstation fetches the
branch from the dev environment over SSH into a temporary repository, checks that it is still the
reviewed commit, runs `spillway-project fetch --rev` then `check --rev` on it when it has a lock file, pushes that commit
alone, opens the pull request and calls `task.publication`; later `task.pull-request` reports
`merged` or `closed`. The project's own pre-push hook runs only from the operator's clone
(`--clone`). While the workstation is off, tasks wait in `publication`. Deploy keys on `dev`
environments become read-only later, not with this work.

`task.review` is for a branch that moved since its review, or that the check refuses: the current head
goes through the tests and both reviews again, in the same attempt. Refused once there is a pull
request.

### Choosing the environment

`environment` is a name or `automatic`: the first `dev` environment, in the operator's order, that
is reachable, has a compatible contract, has the project cloned, offers the capabilities of
`container.requires`, is under `MAX_WORKSPACES`, has the provider of a pickable model and accepts the
project's agent mode ([when isolation is required](spec-hostile-agent.md#when-isolation-is-required)). Waiting
tasks are served in creation order, across projects. A task keeps its environment for all its
attempts, because its work is there. An environment that becomes unreachable leaves its tasks
`running` with `environment_unreachable`: they are never restarted elsewhere automatically.

### The catalogue and the overlay

The orchestrator reads `.spillway/project.toml` and the overlays at the **base branch** of the
project (never from a task's branch), and deduces the active agents with the shared catalogue
function. It refuses a task for an inactive agent (`agent_inactive`). Its catalogue must be the
project's: if the version pinned in `.spillway/lock.toml` is not its own, tasks of that project
wait with `operator` and the message says which version to install. `project.definition` gives
that version as `lock` (`null` without a lock file: nothing is pinned), and the orchestrator holds
the tasks too when the version cannot be read or the environment does not report it. The overlay
is not copied by the orchestrator: the managed agent definition tells the agent to read it.

## Commands

| Command | Class | Arguments and result |
| --- | --- | --- |
| `version`, `status` | R | version and contract; state, since when, projects, counts per task state |
| `configuration.import` | O | `matrix`, `environments[]?`, `shared_agents?`: see [A remote orchestrator](#a-remote-orchestrator); answers `environments`, `public_key` |
| `project.assign` | O | `project`, `environments[]`: starts managing it. `not_configured` if one of them is not known here. |
| `project.stop` | O | `project`, `stop_tasks?`: its waiting tasks are no longer given out, its rules no longer start. Refused with `tasks_running` (their ids in `details.tasks`) while tasks are at work, unless `stop_tasks`: they are stopped and wait again. |
| `project.start` | O | `project`: works on it again |
| `project.export`, `project.import`, `project.release` | O | used to move a project |
| `task.create` | M | `project`, `title`, `type`, `instructions`, `level`, `agent`, `language?`, `environment?`, `card?` |
| `task.list`, `task.show`, `task.log` | R | filters by project and state |
| `task.stop` | M | stops the session; `failed` (`stopped`). The workspace stays. |
| `task.retry` | M | `failed -> waiting`, attempts kept |
| `task.approve` | O | `task`, `level`, `by`, `reason?`; and `repo` under the operator account of a remote environment |
| `task.review` | O | `task`: tests and both reviews again on the current head of the branch; same attempt |
| `task.lower-level` | O | `task`, `level`: under the task's and under the highest one; refused (`invalid_state`) when the task does not wait for an approval, or when a default or its failures would send it back up |
| `task.link`, `task.publication`, `task.pull-request` | O | data from the client |
| `rule.list`, `rule.enable`, `rule.runs` | R, O, R | [spec-rules.md](spec-rules.md) |
| `provider.list` | R | per provider and dev environment: configured, responds; `test: true` tests now |
| `event.list` | R | `after?`: events in order, 1000 at most per answer |

As for `spillway-env`, classes are a **policy**: under one Unix account, the actor is declared,
not verified.

Events: `task.done`, `task.failed`, `task.review_waiting`, `environment.unreachable`. The client
polls them and computes its notifications.

Defaults (orchestrator of a new project, default environment) are settings of the client on the
workstation, not of the orchestrator.

### Stopping one project

`project.stop` stops the work on one project while the others go on (operator, mockup V3). The
project stays assigned, so that no other orchestrator takes it. `status` gives `stopped_at` for
each project. Stopping is all or nothing: if a session cannot be stopped, the project is not.
A task or an approval can still be recorded; nothing starts before `project.start`. Moving a
stopped project starts it on the new orchestrator; a move that fails leaves it stopped.

### Moving a project between workstation and service

Driven by the client: (1) the old orchestrator stops the project's sessions and puts their tasks
back to `waiting`; (2) `project.export`; (3) `project.import` and `project.assign` on the new one;
(4) `project.release` on the old one. Any failure before (4) has the new one export and release what
it took, then assigns the project back to the old one, with the limits it had. A project is managed by an orchestrator only between `assign` and `release`; the client
refuses to assign it twice, and an orchestrator that cannot reach the other refuses the move.
Journal events stay where they were written.

A project that works on `local` does not move: `local` is another machine for the new orchestrator.

### A remote orchestrator

The client sends its configuration (`spillway orchestrator configure`, `configuration.import`):
the matrix without the projects this orchestrator does not manage, and the environments the operator
names, with their confirmed host keys. Never the GitHub access, a private key or the rest of the
list. A machine that also has the role `dev` is refused (`not_permitted`), unless the operator
accepts it (`shared_agents`): its agents could read the key. What the operator wrote on that machine is
not replaced: `invalid_state`. The orchestrator makes its own SSH key and gives only the public
part. Every connection then presents that key alone.

## Rules (reactions)

Specified in [spec-rules.md](spec-rules.md): the file `.spillway/rules.toml`, how events are
seen, what a rule starts. A rule is defined in the project and enabled per project and
environment, outside the repository. A rule that starts an agent runs on a `dev` environment;
another may run on a `runner`.

| Data | Fields |
| --- | --- |
| rule | project, name, trigger, action, scheduled or not, where it runs, enabled per environment |
| pass | when, environment, result (`done`, `failed`, `skipped`), duration, note |

`rule.list`, `rule.enable` and `rule.runs` expose them. A rule that starts an agent creates an
ordinary task: same checks, levels, journal and one agent per workspace.

## State

`~/.local/state/spillway/orchestrator/`, folder 700, files 600: one JSON file per task, written
atomically; append-only event files. No database. Instructions and logs may contain private code:
they never leave the machine except to the operator's client. Finished tasks are kept 90 days.

At start, `serve` reconciles: each `running` task is checked with `agent.show`; a finished session
is processed; a session that is gone gives a failed attempt `interrupted` (outcome `error`).

## Where each screen datum comes from

| Screen datum | Source |
| --- | --- |
| orchestrator of a project: place, state, since | client settings + `status`; `unknown` when unreachable |
| processes: name, place, state, since, projects | `status` of each environment with the role |
| task and its links | `task.show` |
| rules and passes | `rule.list`, `rule.runs` |
| model providers | `provider.list` |
| Overview: environments, version, workspaces, CPU, memory | `spillway-env` (`environment.info`, `environment.stats`) |
| Overview: to handle | `task.list` (`waiting` for approval or operator, `review`, `failed`) |
| Overview: recent activity, notifications | `event.list` |

## Security

- Instructions, briefs, agent output, logs and card titles are untrusted: size-limited, never
  interpreted as commands, never passed to a shell, control characters stripped on display.
- The orchestrator never runs a project's command itself and holds no forge token.
- It needs an SSH key to reach the dev environments. That key must be restricted on each of them
  (root-owned keys file) with the forced command `spillway-env gate orchestrator <project>...`:
  `version`, and `rpc` as the actor `orchestrator`, for the commands of the scheduler and the
  projects named only. The list is one constant
  (`ORCHESTRATOR_COMMANDS`), checked by the tests of both programs.
- **On an environment that is both `orchestrator` and `dev` with shared agents, an agent can read
  that key, the state, the matrix and the journal; on a local one, which has one account, it can
  also approve its own level 5.** The orchestrator warns on such an environment. It does not refuse
  the workstation, which needs both roles; a remote one gets its key only if the operator accepts it
  (`shared_agents`). It runs no unattended level 5 there until agents are isolated.

## Errors

Codes, besides those of the envelope: `unknown_task`, `invalid_state`, `agent_inactive`,
`unknown_level`, `approval_required`, `no_model`, `too_many_attempts`, `journal_unavailable`,
`project_not_assigned`, `project_already_assigned`, `tasks_running`.

## Tests expected

- **Unit**: each state transition, refused ones included; the scheduler with a fake clock and fake
  environments (order, limit, one agent per workspace, unreachable environment); levels and
  attempts with a fake matrix (approval, escalation, quota not counted, cap, reviewer not the
  author); journal values of each call; reconciliation after a restart; export and import.
- **Binary**: `rpc` on each command against a fake `spillway-env` and a fake runner queue on
  `PATH`; a task from creation to `done`; a red test then a fix; a refused review; each error code;
  files in mode 600; hostile strings in titles and logs.
- No test calls a model, a forge or a real environment.

## Implementation order

1. State, task model, `rpc` reads and `task.create` (with `project.assign`, which it needs, and
the part of `serve` that writes). 2. `spillway-env agent.*`. 3. Scheduler and
one attempt, with the journal. 4. Tests through the runner, review, escalation. 5. Publication and
removal after merge. 6. Moving a project, providers, events. 7. Rules
([spec-rules.md](spec-rules.md)).

## Out of scope

The interface, the wording of agent definitions, priorities between projects, automatic resume,
overflow of runs (runq), containerised agents.

## Operator decisions of 2026-12-23

1. `agent.*`, `workspace.changes` and `provider.check` are added to the `spillway-env` contract:
   the orchestrator keeps one channel to an environment, and no command line is ever sent.
2. Only the workstation pushes (2026-12-21): it publishes. Deploy keys on `dev` environments
   become read-only **later**, not now.
3. A project pinning another version than the orchestrator's waits; the operator upgrades both
   together.
4. Rules get a separate spec after their discussion; tasks are built first. (Settled on
   2026-12-26: [spec-rules.md](spec-rules.md).)
5. An environment holding both `orchestrator` and `dev` gets a warning, not a refusal. No
   unattended level 5 there until agents are isolated.
6. Review happens in the same workspace, after the author's session has ended.
7. 6 attempts per task and 2 hours per session by default, both adjustable per project.
