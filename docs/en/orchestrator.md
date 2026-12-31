# spillway-orchestrator

[Français](../fr/orchestrator.md)

Distributes the work between the agents of the projects. Specification:
[spec-orchestrator.md](../../specs/spec-orchestrator.md). Choosing a model is described in
[model-routing.md](model-routing.md).

**Built so far:** tasks are created, worked on by an agent session, reviewed, and then wait for
publication. The workstation publishes it (below).

## Commands

| Command | What it does |
| --- | --- |
| `serve` | Runs until stopped. The only process that writes the state. Refuses to run as root. |
| `serve --attached` | The same, until its standard input is closed: how the desktop application starts it, so that it ends with it. |
| `service install\|remove\|status` | `serve` as a systemd user service. |
| `rpc` | Reads one JSON request on stdin, writes one JSON result line. |
| `version` | Name, version and contracts, as one line of JSON. |
| `routing pick` | Chooses the model of a task. |

`spillway-orchestrator service install` runs `serve` as a systemd user service (no root), which
starts with the session and restarts after a failure; `service remove` and `service status`. On a
server, `loginctl enable-linger` keeps it running without a login. On the workstation, start it from the
[application](desktop.md) instead: it then never works while nobody is there.

## Requests

The envelope, `contract` and exit statuses are those of `spillway-env rpc`:

```bash
echo '{"contract":1,"command":"status","actor":"operator"}' | spillway-orchestrator rpc
```

| Command | Arguments | Needs `serve` |
| --- | --- | --- |
| `version`, `status` | none | No |
| `task.list` | `project?`, `state?`, `full?` (whole tasks, the last 50 log entries) | No |
| `task.show`, `task.log` | `task` | No |
| `configuration.import` (operator) | `matrix` (the text of `routing.toml`), `environments[]?` (`name`, `address`, `fingerprint`, `host_key`), `shared_agents?` | Yes |
| `project.assign` (operator) | `project`, `environments[]`, `max_attempts?` (1 to 100, default 6), `session_timeout_seconds?` (60 to 86400, default 7200) | Yes |
| `task.approve` (operator) | `task`, `level`, `by`, `reason?`; and `repo` [on a remote environment](#approving-the-highest-level) | Yes |
| `task.lower-level` (operator) | `task`, `level` | Yes |
| `task.stop`, `task.retry` | `task` | Yes |
| `task.review` (operator) | `task` | Yes |
| `task.publication` (operator) | `task`, `number`, `title` | Yes |
| `task.pull-request` (operator) | `task`, `state` (`open`, `merged`, `closed`), `done?` (with `closed`: the task is done) | Yes |
| `task.link` (operator) | `task`, `card` (`id`, `title`, `list`) | Yes |
| `project.stop` (operator) | `project`, `stop_tasks?` | Yes |
| `project.start` (operator) | `project` | Yes |
| `project.export`, `project.release` (operator) | `project` | Yes |
| `project.import` (operator) | `project`, `tasks[]`, `rules?` (accepted from older clients, enables nothing) | Yes |
| `rule.list` | `project?` | No |
| `rule.runs` | `project?`, `rule?` | No |
| `rule.enable` (operator) | `project`, `rule`, `environment`, `enabled` | Yes |
| `provider.list` | `test?`, `provider?` | No |
| `event.list` | `after?` | No |
| `task.create` | `project`, `title`, `type`, `instructions`, `level`, `agent`, `language?`, `environment?`, `card?` (`id`, `title`, `list`) | Yes |

`task.create` needs the matrix (`routing.toml`) of this machine, to check the level. `type` and
`agent` take the values of the journal. An agent the project turns off fails the task
(`agent_inactive`) when it would start.

## Client commands

From the workstation, for the operator:

```bash
spillway orchestrator assign <project> <env>... [--orchestrator <env>] \
    [--max-attempts <n>] [--session-timeout <seconds>]
spillway orchestrator stop <project> [--stop-tasks] [--orchestrator <env>]
spillway orchestrator start <project> [--orchestrator <env>]
spillway orchestrator configure <orchestrator> [<env>...] [--projects <a,b>] [--shared-agents]
spillway orchestrator status [--orchestrator <env>] [--json]
spillway task link <task-id> --card <id> --title <title> --list <list> [--orchestrator <env>]
spillway task done <task-id> [--orchestrator <env>]
```

- `assign` gives the project to the orchestrator of `--orchestrator` (default `local`); its tasks
  run on the environments listed, in that order. Each must be known (`spillway env ls`), and a
  remote target whose roles are known must have the role `orchestrator`. Every other known
  environment is asked first: if one already manages the project, or cannot be checked, nothing
  is assigned. An unreachable environment is passed over only when its roles, as last read, do
  not include `orchestrator`. To change orchestrator, use `spillway task move`.
- `stop` stops the work on one project; the others go on. Its waiting tasks are no longer given
  out and its rules start nothing. With tasks at work (a session, its tests or a reviewer) it is
  refused, unless `--stop-tasks`: they are stopped and wait again, and the interrupted attempt
  counts. The project stays assigned, and `start` resumes it. A push made meanwhile is seen then,
  as after a stop of `serve`.
- `configure` prepares a [remote orchestrator](#a-remote-orchestrator).
- `status` lists, for every known environment, the projects its orchestrator manages, their
  environments and since when. It changes nothing. An environment that cannot be asked is listed
  as `unreachable` (or `incompatible`, `error`) and the command succeeds, unless it is the one
  named with `--orchestrator`. One that does not answer and whose roles, as last read, do not
  include `orchestrator` is left out, as is a workstation without `spillway-orchestrator`.
- `link` records the card of a task, with the identifier, title and list given: the client does
  not read a card board.
- `done` is described under [Publication](#publication).

## Environments

The environments of a project are reached by name: `local` runs `spillway-env` on this machine,
any other name is read in `environments.toml`, next to the matrix, with its confirmed host key
(the file `spillway env add` writes). An orchestrator refuses a project whose environments it does
not know (`not_configured`).

A project is named as in the matrix; it matches the repository `[<group>/]<project>` of an
environment by its last part.

### A remote orchestrator

`serve` runs there as on the workstation, with a configuration of its own, sent by:

```bash
spillway orchestrator configure orch-server-1 dev-server-1 dev-server-2 --projects demo-site
```

- It concerns the projects this orchestrator manages now and those of `--projects`.
- It copies the matrix, without your other projects and without its comments, and the environments
  named, with the host keys you confirmed. Nothing else: no GitHub access, no other project or
  environment, none of your keys. `local` is refused: there, it would
  be the other machine.
- Run it again after each change of the matrix. Without environments, those it has are kept; with
  some, they replace the list. One that a project of that orchestrator works on cannot be left out.
- A machine that also has the role `dev` is refused: its agents could read the key and use it on
  every environment that authorizes it. Prefer a machine without agents; `--shared-agents` accepts
  the risk.
- Before moving another project there, run it again with that project, and change the file below:
  until then the environments refuse what is asked for it, and its tasks wait.
- It never replaces a matrix or a list written on that machine by hand or by `spillway env`.
- The orchestrator makes its own SSH key, `orchestrator_key`, next to its matrix. The private part
  never leaves the machine, and `configure` prints the public part. To change the key, delete the
  file there, run `configure` again, and change its file on each environment.

`configure` prints the public key and the projects it is for. As root, on each environment named,
write them to `/etc/spillway/orchestrator-clients/<orchestrator>.pub`:

```text
# projects: demo-site
ssh-ed25519 AAAA...
```

then run `bootstrap.sh keys`. It writes the restricted line for the agent account and leaves the
other keys as they are: the key opens no shell and forwards nothing, see
[the gate](spillway-env.md#key-of-a-remote-orchestrator). Never paste the key itself in an
`authorized_keys` file: alone, it opens a shell.

- `# from: 100.64.0.10`, before the key, narrows the addresses it may come from (default: the
  tailnet).
- Where a project is in a group, write `<group>/<project>`. A short name covers the only project of
  that name on the environment, or the one outside a group: if that one is removed, the same line
  would cover its namesake in a group.
- To revoke the key, delete the file and run `bootstrap.sh keys` again. If that ends with an error,
  the key still gives access.

The key can still start agents and run approved commands for its projects: revoke it as soon
as the orchestrator's machine is in doubt. The projects bound what the key can ask, not what an
agent it starts can reach: until agents are isolated, those of an environment share one account.

## What `serve` does

**Not unattended yet** (operator decision, 2026-12-26): step 1 of the
[spec](../../specs/spec-hostile-agent.md#order) comes first. Stay there while `serve` runs tasks.

Every 5 seconds, oldest task first:

- **A waiting task** takes the first environment of its project that answers, has the role `dev`,
  holds the repository, has a free place and a configured provider for a pickable model. Then
  `workspace.up` on the branch `task/<day>-<id>`, a `start` in the journal, and `agent.start`.
  A task keeps its environment once its work is there.
- **A running task** is read with `agent.show`. A session that is gone is a failed attempt
  (`interrupted`). Past the time limit it is stopped.
- **A session that says `done`** is followed by the project's tests (`workspace.tests-start`,
  `tests-show`), if its base branch declares any. They must pass: a red run is a failure, and the
  `fixer` gets the end of the output. A runner that cannot be reached, a missing command, image or
  approval, or uncommitted files make the task wait (`runner`, `operator`); it is never passed on.
- **An ended attempt** is journalled (`finish`). Passed work goes to `review`; anything else makes
  a new attempt, until `max_attempts` since the last `task.retry`. After a
  quota or a provider error the model is left aside for an hour.

- **A finished work is reviewed** by `review-code` then `review-security`, each a session in the
  same workspace, with another model than the author's. The verdict is the reviewer's last line,
  with a code chosen for that round. `changes` or `rejected` is a failure: a `fixer` gets the
  remarks. Red tests, a refused review and `gave-up` are failures, and two failures move the task a level up (the matrix's `max_failures`). A session
  without a verdict, or a branch that changed meanwhile, is not a failure: it is done again, and
  after three in a row only every 5 minutes.
- **An accepted work is started again** with `workspace.up`, so that the workspace shows it even if
  the application only reads its files when it starts. The project's command must
  [replace what already runs](spillway-env.md#workspaces). Until then, its URL may show an earlier
  state. If the start is refused or fails (for example, the agent changed the `workspace.up`
  command, which then needs your approval), the task's log and the workspace say why, and the task
  still waits for publication: solve the cause, then start the workspace again.

| Waits for | Meaning |
| --- | --- |
| `approval` | the top level: [`task.approve`](#approving-the-highest-level), or `task.lower-level` |
| `no_environment`, `limit`, `no_model` | looked at again after 30 seconds |
| `operator` | something was refused (see the task's log), tried again after 5 minutes |
| `environment_unreachable` | still running there; never restarted elsewhere |
| `reviewer` | a review is due or running |
| `publication` | accepted: to be pushed by the workstation |

An environment that has both the roles `orchestrator` and `dev` runs no top level by default of a
project or a role without `task.approve`: its agents can read what the orchestrator holds. When the
orchestrator's own machine has both, `serve` says so at start and `status` lists it in `warnings`.

Where [isolation is required](spillway-env.md#agents), an environment takes no task of a `standard`
project. If no other environment of the project takes it, the task waits with `operator`, its log says
what to do, and no attempt is lost. A review that is due waits too.

The definition of the base branch (`project.definition`) says which agents and reviewers are on,
and the language of a task that names none.

The same answer gives the Spillway version that the base branch pins in `.spillway/lock.toml`. A
project without that file pins nothing. Otherwise the version must be exactly the orchestrator's:
while it is not, the project's tasks wait with `operator` and their log says which version to
install. They also wait when the file cannot be read, or when the environment's `spillway-env` is
too old to report it. No other environment is then tried: the pin is the project's, so fetch a clone
that is behind. A review that is due waits too.

Requests that change something are answered one at a time, and `task.stop` calls the
environment. One `workspace.up` at a time: a long one delays the other tasks.

## Approving the highest level

An approval is of one task of one repository, and serves every later attempt of that task.

**On a remote environment, only the operator account approves**: send the request to the
orchestrator's machine under that account, with the repository of the task (`owner/repo`). The
agents' account gets `not_permitted`.

```bash
echo '{"contract":1,"command":"task.approve","actor":"operator","args":{"task":"<task-id>",
  "repo":"acme/demo-site","level":5,"by":"operator"}}' | ssh dev-operator spillway-orchestrator rpc
```

- The approval is in `/var/lib/spillway/operator/levels.json`, trusted under the same conditions as
  the [approvals of commands](spillway-env.md#approval-of-project-commands). If it cannot be, nothing
  is approved and the task's log says why. `serve` copies it to the journal when an attempt uses it;
  one that is only in the journal, or recorded with `spillway-log approve`, does not count there.
- The operator account cannot read the tasks, so neither the task, the repository nor the level is
  checked, and the answer says so (`note`). `serve` looks again within a minute: a task that still
  waits was not the one approved.
- The last approval of a task replaces the one before. The 300 most recent are kept.
- Tasks approved before this version have to be approved again.

On a local environment there is one account and the actor is declared: the approval is in the
journal, and `repo` is not given.

## Rules

A project can define reactions in [`.spillway/rules.toml`](spillway-project.md#rules): on a push,
an opened pull request or a time of day, start an agent or a run. `serve` reads them from the base
branch of the project. A rule starts nothing until the operator enables it, per environment:

```bash
echo '{"contract":1,"command":"rule.enable","actor":"operator","args":{"project":"demo-site",
  "rule":"security","environment":"dev-server-1","enabled":true}}' | spillway-orchestrator rpc
```

**On a remote environment, only the operator account enables a rule**: send the request to the
orchestrator's machine under that account (`... | ssh dev-operator spillway-orchestrator rpc`). The
agents' account gets `not_permitted`, and what it writes in the state of the orchestrator enables
nothing.

- The choice is in `/var/lib/spillway/operator/rules.json`, trusted under the same conditions as the
  [approvals](spillway-env.md#approval-of-project-commands). If it cannot be, no rule is enabled and
  `rule.list` says why (`switches_error`).
- Turning a rule off always works, from both accounts, and drops the passes that wait. From the
  agents' account it holds until the operator account enables the rule again, but that record is the
  agents' account's: to be sure, turn it off under the operator account too.
- The operator account cannot read the state of the orchestrator, so neither the names nor the
  presence of a runner are checked, and the answer says so (`note`): look at `rule.list`, under the
  agents' account, afterwards. `serve` sees the change within a minute.
- `serve` refuses to run under the operator account.
- Rules enabled before this version are off: enable them again.

On a local environment there is one account and the actor is declared: enable no rule there while
agents run without someone watching.

- A rule that starts an agent is enabled on a `dev` environment of the project, one that starts a
  run on a runner that such an environment uses. The command of a run must first be approved on
  the environment that uses the runner (`spillway-env project approve`).
- `serve` asks the forge every minute, through the deploy key of an environment: there is no
  webhook and no token. What was there before a rule is enabled starts nothing; the first look after
  that only takes note.
- On a workstation, rules only start while it is on. A scheduled time missed by more than 10
  minutes is listed as `skipped`, not caught up.
- A pull request from a fork is skipped.
- The agents that only report (`project-lead`, `review-*`) end as `done` with their report in
  `task.show` (`report`). The work of another agent waits for [publication](#publication).
- `rule.list` gives each rule, where it is enabled and its last pass, or why the rules cannot be
  read; `rule.runs` its last passes (without
  `rule`, those of every rule), with a `reason` for each one that failed or was skipped.

## Publication

Only the workstation pushes. For a task that waits in `publication`, use its page in the application,
or:

```bash
spillway task publish <task-id> [--title <title>] [--clone <your clone>] [--orchestrator <env>]
spillway task review <task-id> [--orchestrator <env>]
spillway task sync <task-id> [--orchestrator <env>]
spillway task done <task-id> [--orchestrator <env>]
```

`publish` has four steps and stops at the first one that fails:

1. It fetches the branch from the environment of the task, into a temporary repository that it
   removes at the end.
2. It checks that the branch is still at the commit the reviewers accepted.
3. It runs `spillway-project check` on that commit, if the project is managed by Spillway, then
   pushes that commit only, with your own Git access.
4. It opens the pull request, with the title of the task or the one of `--title`, and reports it with
   `task.publication`.

The check runs at the version of Spillway the project pins. If this workstation does not have it,
`publish` installs it first, from the releases of Spillway only, against the checksum of the lock and
the [release signature](spillway-project.md#signature). When it cannot, nothing is sent and
the work does not need another review: solve the cause, then publish again. Without a release key on
this workstation, the signature is not checked: the summary of the application and the command say
so, and the publication goes on.

The branch is never checked out, so none of its code runs on the workstation. The project's own
`pre-push` hook does not run either: its CI checks the pull request. To run that hook, give your own
clone with `--clone`: the branch then goes through it.

If the branch changed since the review, or if the check refuses it, nothing is sent. `task review`
runs the tests and both reviews again on what the branch holds now, in the same attempt. It is
refused once the task has a pull request.

`sync` asks GitHub what became of the pull request and reports it with `task.pull-request`. The
application does it when you open the page of the task, and every 10 minutes for the open pull requests
while it runs, window closed or not.

- **Merged**: the task is `done` and `serve` removes its workspace with `workspace.down` without
  `force`. A worktree with changes stays, and the task's log says so.
- **Closed without merge**: the task stays in review. Stop it, leave it, reopen the pull request on
  GitHub, or close the task as done with `task done`.

`done` asks GitHub first: it refuses a pull request that is still open, and reports a merged one as
`merged`. A task with no pull request cannot be closed as done. As for a merge, `serve` then removes
the workspace, without `force`.

## Moving a project, providers, events

`spillway task move <project> --from <env> --to <env>` exports the project (its sessions are
stopped and their tasks wait again), imports its tasks one by one on the new orchestrator, assigns
it there and releases the old one. A failure before the release gives it back to the old one.
A project that works on `local` does not move, since `local` is another machine for the new
orchestrator, and the new one must know its environments (`configure`).
Approvals stay on the old machine: a task at the top level needs `task.approve`
again. Its rules are turned off on the new one, whatever the old one says: `task move` lists those
to enable again. Journal events stay where they were written.

`provider.list` asks each development environment of the managed projects (`test: true` runs the
providers' test commands, `provider` only that one's). `event.list` gives at most 1000 events after the number `after`:
`task.done`, `task.failed`, `task.review_waiting` (a task now waits for publication) and
`environment.unreachable`. They are kept in `events.jsonl`, in the state folder, without limit: once there are 10,000 of them, the older half moves to `events.old.jsonl`, which `event.list` does not read.

## State

`spillway/orchestrator/` under `$XDG_STATE_HOME` or `~/.local/state`: folders in mode 700, files
in mode 600, one JSON file per task. Instructions may hold private code: the folder stays on the
machine. A `done` or `failed` task is removed 90 days after its last log entry; a `done` one whose
workspace is still to be removed stays. At start, `serve` carries on from the files: a running task
whose session is gone is a failed attempt (`interrupted`).
