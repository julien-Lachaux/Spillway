# Spec: the reaction rules

A rule starts work without anyone asking: on an event, it launches one agent or one run. Related:
[spec-orchestrator.md](spec-orchestrator.md) (which watches and starts),
[spec-agent-catalogue.md](spec-agent-catalogue.md) (which agents a project has),
[spec-runq.md](spec-runq.md) (runs).

## Operator decisions

1. 2026-12-26: **rules and agents are separate.** An agent says who does the work, a rule says
   when. A rule launches either an active agent or a run on a runner. A rule whose agent is
   inactive is flagged and does not start.
2. 2026-12-26: rules are defined in a file of their own, `.spillway/rules.toml`, with its own
   schema. They are enabled in the interface, per project and per environment.
3. 2026-12-26: the Rules screen shows, for each rule, its event, what it launches, where that runs
   and its switch. The name of the agent is always a link to its definition on the project page.
4. 2026-12-21: a rule that launches an agent stays on a `dev` environment, since a runner has
   neither agent nor secret. 2026-12-26: a rule that is only a run goes to a runner only.

## The file

`.spillway/rules.toml`, optional, written by the project. Schema:
[project-rules.schema.json](project-rules.schema.json).

```toml
schema_version = 1

[rules.security]
title = "Security analysis on each push"
on = "push"
branches = ["main", "release/*"]    # default: the base branch
agent = "review-security"
level = 3
instructions = "Read the commits of this push and list the risks, the worst first."

[rules.nightly-audit]
title = "Nightly dependency audit"
on = "schedule"
at = "03:00"
days = ["mon", "thu"]               # default: every day
timezone = "Europe/Paris"           # default: UTC
run = ["make", "audit"]
```

- The name of the table identifies the rule. Renaming a rule turns it off.
- `on` is `push` (new commits on a watched branch, a new branch included), `pull-request` (one is
  opened) or `schedule`. The fields of another event are refused (`rule_field_unused`).
- Exactly one of `agent` and `run` (`rule_action`). An agent needs `level` and `instructions`.
- `run` is an argv, never a shell line, as the other commands of a project.
- An agent that writes is only allowed on a `schedule` (`rule_agent_writes`): its own push would
  start it again. On `push` and `pull-request`, only the agents that report are accepted:
  `project-lead` and `review-*`.
- The file never says whether a rule is enabled.

`spillway-project check` validates the file, and warns about a rule whose agent is inactive
(`rule_agent_inactive`). A file with an error has no rule: none of it is used.

## What is trusted

The rules are read at the head of the **base branch**, never from the branch or the pull request
of the event: whoever pushes a branch cannot choose what runs. What is enabled is outside the
repository. On a remote environment the operator account says it, in the folder that holds its
approvals (`rules.json`, by project, rule and environment, with the time): `serve` only reads it, and
its own state can only turn a rule off. A choice counts if it is later than the assignment of the
project and than the last time the rule was turned off from the agents' account. On a local
environment, which has one account, it is in the state of the orchestrator and the actor is declared
(`spec-orchestrator.md`, Security): no rule is enabled there while agents run unattended.

The argv of a run also needs the operator's approval on the environment that asks for it
(`spillway-env project approve`, name `rules.<rule>`), which also covers the files the argv names,
as they are at the commit the run is about: a push that changes the script of a rule does not run
it. What a tool reads by itself (a makefile, a lock file) is not covered, as for the tests of a
workspace: on the runner, a run executes code of the pushed branch. The operator account runs
none (`not_permitted`).

A pull request whose head is on no branch of the repository comes from a fork: it is skipped
(`fork`). Names from the forge are cleaned before they reach a brief, and are data there.

## Watching the forge

No forge token leaves the workstation, so nothing is notified: the orchestrator asks. Every 60
seconds for a project with an enabled rule (300 otherwise), `project.refs` lists the branches and
pull requests with `git ls-remote` and the deploy key of a `dev` environment of the project, and
the orchestrator compares them with the previous look.

- The first look starts nothing. Enabling the first rule of a project starts from a new look.
- Two pushes between two looks are one event.
- A new head on an open pull request is not an opening; it is a push on its branch.
- When no environment answers, the known rules stay, the error is shown, and the events wait for
  the next look that works.
- A schedule more than 10 minutes late is not caught up: one `skipped` pass (`missed`) says how
  many times were missed. This is the case of an orchestrator on a workstation that was off.

## Starting

One pass at a time per rule and environment; the others wait, 10 at most (`too_many`). A push on
a branch whose pass still waits replaces its commit.

- **Agent**: an ordinary task (same checks, levels, journal, one agent per workspace), on the
  environment where the rule is enabled, with a workspace that starts at the commit of the event.
  The work of an agent that only reports is its report: no tests, no review, no publication, and
  never a `fixer`. The work of another agent follows the usual path up to `publication`, where the
  pass ends: publishing is the operator's.
- **Run**: `rule.start` on the `dev` environment that uses the runner. It checks out the commit in
  a detached worktree of its own, takes no workspace and leaves no branch, and sends the argv to
  the runner through `runq-remote`. The identifier of the pass makes the request safe to repeat.
  An environment that does not answer is tried again for an hour.

| `result` | `reason` |
| --- | --- |
| `done` | `done`, `to_publish` |
| `failed` | `task_failed`, `task_gone`, `unknown_level`, `environment`, `not_approved`, `refused`, `exit_status`, `runner_unreachable`, `timeout`, `cancelled`, `unreachable`, `error` |
| `skipped` | `agent_inactive`, `rule_gone`, `disabled`, `fork`, `missed`, `no_commit`, `too_many` |

## Commands of the orchestrator

| Command | Class | Arguments and result |
| --- | --- | --- |
| `rule.list` | R | `project?`: per project, `checked_at`, `error`, `problems` and the rules: trigger, action, `role` (`dev`, `runner`), `next_at`, `agent_active`, `environments[]` (`name`, `enabled`, `since`, `reason`), `last_pass`, `pass_count` (what `rule.runs` gives) |
| `rule.runs` | R | `project?`, `rule?`: the passes, the last first. Of one rule: its 50 finished ones kept and those that wait. Without `rule`, those of the project or of every project, 500 at most, each with its `project` and `rule`. `rule` alone is refused |
| `rule.enable` | O | `project`, `rule`, `environment`, `enabled`. Disabling always works and drops the passes that wait; what has started goes on. |

The `reason` of an environment is `unreachable`, `not_cloned`, `ambiguous` (several projects have
this name there) or `incompatible` (its `spillway-env` is too old): the rule cannot be enabled there.

On a remote environment, `rule.enable` with `enabled: true` is `not_permitted` outside the operator
account; under it, `spillway-orchestrator rpc` writes the choice itself, and `rule` is null in its
answer. `rule.list` also gives `enabled_by` (`operator-account` or `declared`) and, by project,
`switches_error`.

Moving a project carries neither the passes nor what is enabled: another machine does not decide what
runs here. `project.export` gives the rules that were enabled, so that the client can list them.

## Commands of `spillway-env`

| Command | Class | Arguments and result |
| --- | --- | --- |
| `project.refs` | R | `project`: `branches[]` (`name`, `commit`), `pull_requests[]` (`number`, `commit`), `truncated` |
| `rule.start` | operator, orchestrator | `project`, `rule`, `base`, `commit`, `id` |
| `rule.show` | R | `id`, `tail?`: `state`, `outcome` (as `workspace.tests-show`), `exit_code`, times, `lines` |

`project.definition` also returns `rules`, and accepts `fetch`.

## Limits

- Pull requests are seen through the refs a GitHub repository publishes. Another forge needs its
  own names for them; pushes and schedules work anywhere.
- Each pass of an agent uses a workspace, so a place of the environment, until it ends.
- A passed run says nothing on the forge: Spillway keeps no token that could write a status.

## Tests expected

- **Unit**: schema and each problem code; branches watched; schedules across time zones and
  clock changes; events with a fake clock and fake environments (first look, push, fork, missed
  time, inactive agent, replaced commit, retry, removal of a rule, move of a project).
- **Binary**: `check` on a project with rules; `project.refs`, `rule.start` and `rule.show` against
  a real Git repository and a fake runner; `rule.*` of the orchestrator, refusals included.
