# Task: the run queue (`runq`): heavy runs on a runner environment, in arrival order

Area: the environment tooling (see its `CLAUDE.md`), folders `runq/` and `tests/`. Scope `vps`.
Tier: to be assigned by the operator.

This spec describes the prototype written on 2026-12-17 and 2026-12-18, in service for another
project, and brought into the repo **without behaviour change**. It is the reference for the
scripts under `runq/` and for `tests/runq.bats`.

## Why

Heavy runs of a project (pre-commit, commits, unit and e2e tests, typecheck, full project check)
no longer run on the environment that asks for them. They run on a dedicated environment with the
`runner` role, in arrival order, within the runner's run limit. Measured on the prototype: a
pre-push pass took 125 s on the runner against 468 s locally the day before.

Vocabulary: an **environment** has roles (`dev`, `runner`, `orchestrator`); a **run** is what a
runner executes; a **task** is one queued request, identified by its task id (`<task>`).

## Use cases

1. **Pre-push on the operator workstation** (operator's decision, 2026-12-21). Pushes are made
   only from the operator workstation; dev environments never push. Before each push, the
   project's pre-push hooks (including `spillway-project check --rev <sha>`) run as a run on a
   runner, through `runq-remote`. The workstation is therefore a `runq-remote` client like the
   dev environments. It may also carry the `runner` role itself (`sensei` cumulates any role):
   the pre-push run then executes on it like on any runner.
   **No runner reachable (exit 69):** the hook waits and retries every 30 s for at most 1 h,
   then fails the push with a message naming the runner; the operator retries it by hand from
   the interface or the CLI. It never falls back to a local check, and Ctrl-C aborts with 130
   (operator decision, 2026-12-21; the hook belongs to `specs/spec-spillway-project.md`).
2. **Hooks and checks of a dev environment**: pre-commit, tests, typecheck launched by an agent
   in a workspace go through `runq-remote -- <command>` instead of running locally.

## Architecture

| File | Runs on | Installed at | Role |
|---|---|---|---|
| `runq/server/runq` | runner, account of the runs | `/usr/local/lib/spillway/runq/runq` | queue, working directory, run |
| `runq/server/runq-gate` | runner, account of the runs | `/usr/local/lib/spillway/runq/runq-gate` | SSH forced command: filters requests |
| `runq/client/runq-remote` | dev environment, operator workstation | `~/.local/bin/runq-remote` | snapshot, push, follow-up, exit code |
| `bin/spillway-settings.sh` | both | `spillway-settings`, next to the programs above | reads the settings, former names included; without it they stop with code 64 |

Dependencies: `bash`, `git`, `flock`, `setsid`, `base64`, `ssh`. No daemon: the queue exists only
through the live `runq run` processes and their tickets.

1. `runq-remote -- <cmd>` snapshots the working directory into a temporary git commit (tracked
   files, modified or not, and new files that are not ignored), through a temporary index: neither
   the index nor `HEAD` change, no hook fires.
2. It pushes the commit to the project's bare repo on the runner under `refs/runq/<task>` (and the
   client's base under `refs/runq/<task>.base`, see "Base" below).
3. It opens an SSH session asking `runq run <project> <task> <commit>`. Label, sub-folder and
   command arguments follow on the session's input, base64-encoded, one per line, then `GO`; none
   of them goes through a shell. The input then stays open.
4. On the runner, `runq` hands out a numbered ticket under a short lock, waits until its ticket is
   at the head, checks the commit out in the project's working directory, and runs the command in
   its own session (`setsid`).
5. Output comes back live; the command's exit code becomes `runq-remote`'s.

### Layout choice: a `runq/` sub-folder

The three scripts go in `runq/server/` and `runq/client/`, not in `bin/` and `client/`:

- they are not commands of the whole machine: root's `/usr/local/lib/spillway/runq/` on the runner
  (installed by `bootstrap.sh`, see [spec-bootstrap-roles.md](spec-bootstrap-roles.md)),
  `~/.local/bin/` on a client;
- `runq-gate` executes `runq` from its own folder (`$here/runq`): the two are installed together,
  under their final names, without `.sh`;
- they are whole programs with no pure helpers to source, so the `bin/` and `client/`
  convention (sourceable file, `main` guard) would mean a code change.

`shellcheck` covers them explicitly (see "Done when"). The fake `ssh` of the tests is
`tests/runq-fake-ssh`.

## Contract (must not change: another project depends on it)

- CLI: `runq-remote [--project P] [--label L] -- <command…>`,
  `runq-remote status | cancel <task> | log <task> | declare <project>`.
- Exit codes of `runq-remote`: the remote command's when it ran; `69` (`EX_UNAVAILABLE`) runner
  unreachable or snapshot not transferred, **nothing ran** (the caller may fall back); `124`
  timeout; `130` cancelled or client disconnected; `64` (`EX_USAGE`) usage, missing setting or
  refused request (`2` before 2026-12-23). A command may end with any of these numbers: the status
  is the command's when the runner wrote `runq: end of <task>: code <status>, done, <n> s` on
  stderr. Callers that judge a run (`workspace.tests`) read that line, which every version of
  `runq` writes.
- Client settings, strongest first: option, environment `SPILLWAY_RUNQ_HOST`,
  `SPILLWAY_RUNQ_PROJECT`, `SPILLWAY_RUNQ_SSH`, then `git config runq.host`, `git config runq.project`, then the file
  `${XDG_CONFIG_HOME:-~/.config}/runq/config`. Also `SPILLWAY_RUNQ_BASE` / `git config runq.base`.
- Former names (operator's decision, 2026-12-22: every setting is named `SPILLWAY_<NAME>`): the same
  settings without `SPILLWAY_`, on the client, on the runner and in `project.conf`, still work with
  a warning on stderr when the new name is not set. A run receives its task and project as
  `SPILLWAY_RUNQ_JOB` and `SPILLWAY_RUNQ_PROJECT`, and still as `RUNQ_JOB` and `RUNQ_PROJECT`.
- Wire protocol: the six requests accepted by `runq-gate` (below) and the stdin header.

Messages and comments were translated to English when the scripts entered the repo; the
`history.tsv` outcome column now reads `done`, `cancelled`, `disconnected`, `timeout`. Nothing
else changed (exit codes, protocol, file layout, timings).

## Queue

State in `$SPILLWAY_RUNQ_HOME` on the runner: the environment variable, else the key of
`/etc/spillway/environment.conf` (`/var/lib/spillway/runq` on a runner made by `bootstrap.sh`), else
`~/runq`. Run by root, `runq` re-executes itself as `SPILLWAY_RUNNER_USER`. The queue is written with
`umask 027`; the command of a run keeps the umask of the account.

- `queue/seq`: last ticket number handed out.
- `queue/tickets/<number on 12 digits>`: one file per live task (task, project, pid and start
  time of the owner process, client, label, command, commit, state, process group of the
  command). The order of the names is the arrival order.
- `queue/.lock`: `flock` held for milliseconds to read or change `seq` and `tickets`. Never held
  during a run, never inherited by the command.

Single rule: **only the ticket at the head may run.** Each waiting `runq run` re-reads the queue
every `SPILLWAY_RUNQ_POLL` seconds (default 1) under the lock and reaps on the way:

- owner alive (same pid **and** same start time, from `/proc/<pid>/stat`): the ticket stays;
- owner dead, command still alive: the command's group gets `TERM`, then `KILL` after
  `SPILLWAY_RUNQ_KILL_GRACE` seconds (default 15); the ticket stays at the head while a process of the
  group lives, so the next task never starts next to an orphan;
- owner dead, no command left: the ticket is removed.

A reboot of the runner therefore empties the queue by itself. Tickets rather than a plain `flock`:
`flock` does not guarantee the order of service between waiters, and a lock descriptor inherited
by a daemon (build-tool daemon, container monitor) would block the queue after the run ends.

**Descriptors.** The command is started with descriptors 5 (client input) and 8 (queue lock)
closed, and stdin from `/dev/null`: a daemon it detaches keeps neither the client's input nor the
lock. The guards close the log descriptor.

## Working directory and project settings

`runq init <project> [--seed <local clone>]` creates:

- `repos/<project>.git`: bare repo. Its `pre-receive` hook refuses any ref outside `refs/runq/*`.
  A task's refs are deleted when the task ends.
- `projects/<project>/project.conf`: environment variables of the runs (read by bash).
- `projects/<project>/dotenv` (optional): copied to `.env` at the root before each run. The
  client's `.env` never travels (it is ignored, so not in the snapshot).
- `projects/<project>/prepare` (optional, executable): run in the working directory before the
  command (e.g. install dependencies).

`runq declare <project>` does the same, and stores the settings of the project's definition in
`projects/<project>/declared`. It reads them on its input, one per line, the value in base64, then
`GO`: `E <NAME=value>` (50 at most), `P <argument>` of the preparation command (64 at most, in
order), `T <content>` of the `.env` (one), `R <repository>` the project comes from (one, see below). 1 MiB in all. Everything is checked before the first write,
and the file is moved in place: a run reads the former settings or the new ones. The values are data:
no shell evaluates them. The three files above are written by hand on the runner and stay stronger.
`spillway-env project run-settings` prints this input.

**Who declares a project** (operator decision, 2026-12-26). The clients, with the key of the runs:
`runq-remote declare <project>` hands its input to `runq declare <project>` through `runq-gate`, which
gives it 60 s. Exit 0, 69 (runner unreachable) or 64 (refused; nothing changed). `workspace up` does it each
time on an environment with a runner, because the runner may have been installed again and the settings
may have changed; a failure is the warning `runner_project_undeclared` and the workspace starts. The other
way, a separate administration access, would have asked for a command as root for each project and each
change.

**One name, one repository.** The `R` line is the `origin` of the clone as `<host>/<path>`, in lower case,
without user, token, port or `.git`, so that SSH and HTTPS give the same value (200 characters at most).
`spillway-env` leaves it out for a local path or an SSH alias that is not Spillway's. The first one received
is kept in `projects/<project>/repository`; a declaration with another one, or none, is then refused (64),
changes nothing, and its message names `runs.project_name`. The comparison and the writes are under one
lock. A project without that file takes the first one it receives. `runq forget <project>`, on the runner
only, removes it for a repository that moved. This is a protection against a mistake: all clients share the
same rights and state the repository themselves, so it does not stop a malicious one.

`work/<project>` is the single working directory, created by the first run and reused. It is an
**independent git repo that reads the bare repo's objects through `alternates` without sharing its
configuration**. With a `git worktree` of the bare repo, husky's `core.hooksPath` (set on every
dependency install) landed in the bare repo's config and disarmed its `pre-receive` hook (seen on
2026-12-17, fixed, covered by test P25). Between runs: `git checkout -f` of the new commit, then
`git clean -fd`; ignored files (dependencies, caches, build output) stay, which keeps runs fast.
`runq clean <project>` resets everything through the queue.

`$SPILLWAY_RUNQ_HOME/env.sh`, if present, is sourced first (tool `PATH`): a forced-command SSH session does
not read `.bashrc`.

### Base (`origin/develop` of the client)

The base comes from the client, not from the forge, so a run compares the snapshot with the base
of the environment that sent it. `runq-remote` sends the commit of `refs/remotes/$SPILLWAY_RUNQ_BASE`
(default `origin/develop`; empty: none) in the same push, as `refs/runq/<task>.base`. The run
removes every `refs/remotes/*` of the working directory, then sets the received base as
`refs/remotes/$SPILLWAY_RUNQ_BASE_REF` (`project.conf`, default `origin/develop`). Base missing on the
client: the run starts without one.

## Stops

| Cause | Detection | Code |
|---|---|---|
| `runq-remote cancel <task>` or `runq cancel` | `TERM` to the owner | 130 |
| client killed (Ctrl-C, agent stopped) | the SSH session's input closes; the watcher sends **`USR1`** (not `HUP`: a launcher under `nohup` would hide it) | 130 |
| network cut | `ServerAliveInterval` on the client (1 min); `ClientAliveInterval` on the runner | 69 on the client |
| timeout (`SPILLWAY_RUNQ_JOB_TIMEOUT`, default 3 h) | internal guard, `ALRM` | 124 |
| `runq` killed by `kill -9` | reaping by the next waiting task | n/a |

The command runs in its own session: stops target the whole group. Containers started by the
command are not in the group and stay up between runs, on purpose.

## Security

- The runner key of a client is restricted in `authorized_keys`:
  `restrict,command="/usr/local/lib/spillway/runq/runq-gate <client>",from="<private-network-ranges>" ssh-ed25519 … runq <client>`.
  `restrict` cuts terminal, port forwarding, agent and X11. `<client>` is recorded in the ticket and
  the history; a gate called without it records the address.
- `runq-gate` accepts only: `git-receive-pack '<project>.git'` (write only, to the project's bare
  repo), `runq run <project> <task> <commit>`, `runq declare <project>`, `runq status`,
  `runq cancel <task>`, `runq log <task>`. Project, task and commit are checked by regular expression and never
  re-evaluated by a shell.
- **What the gate protects:** the key gives no shell, no repo read, no tunnel. Stolen, it lets one
  queue runs, clog the queue, create projects and replace their declared settings (not the files written
  by hand on the runner). A run could already do the last two, as the account that owns them.
- **What it does not protect:** a run executes an arbitrary command on arbitrary code under the
  runner's work account. That is the runner's role. The protection is the **isolation of the
  environment** (account without sudo, private network policy that forbids the runner to reach
  dev and production environments), not the gate. The code under test cannot change the programs,
  but it can change the queue, the logs and the other projects of the same runner: the hook and the
  gate protect against a stolen key and mistakes, not against a malicious commit one accepted to run.
- **No secret on a runner**, ever: no forge token, no deploy key, no production `.env`.
- The client key has no passphrase (hooks run without a terminal): every process of the client
  account can use it. That is the intended perimeter.
- `cancel` has no owner: any client can cancel any task (open question below).

## Limits

1. **One run at a time** per runner (see "Divergence from decisions").
2. No priority, no overtaking: strict arrival order.
3. Runner unreachable: `runq-remote` returns 69; the caller decides what to do (the pre-push
   hook waits and retries, see "Use cases").
4. One working directory per project, shared between branches: an ignored file produced by one
   branch can survive into the next. When in doubt: `runq clean`.
5. The order is the arrival of `runq run`, after the push: two requests less than a second apart
   may swap.
6. First push of a project sends the whole history unless the bare repo was seeded (`--seed`).
7. Logs: the 50 most recent (`SPILLWAY_RUNQ_LOG_KEEP`) are kept; `history.tsv` has one line per task, whose
   last column is the commit (absent from the lines written before 2026-12-25).

## Divergence from decisions

- **Who may cancel** (operator decision, 2026-12-21): `runq cancel <task>` is allowed only to the
  client that submitted the run, or to a `sensei` environment. The prototype lets any client
  holding the restricted key cancel any task. Future work: record the submitting client's key
  identity with the ticket and check it in `runq-gate`, with a separate key (or key option) for
  `sensei`; a refused cancel exits 2 with a message, and a bats case covers both paths.

- **Parallel runs.** The prototype runs one task at a time per runner. The decision of 2026-12-19
  is `SPILLWAY_MAX_RUNS` runs in parallel per runner (default 1), capped by a root-owned
  `SPILLWAY_MAX_RUNS_CEILING`. Future work, not implemented here: the head rule becomes "the first
  `SPILLWAY_MAX_RUNS` tickets may run", which needs one working directory per slot.
- **Containers.** The decisions say declared commands run only in containers, never directly on
  the environment (runs stay in containers; only workspace commands are exempt, 2026-12-21).
  `runq` runs them directly under the work account, with the environment's isolation as
  protection. To reconcile through the `spillway-engine` crate (`specs/spec-container-engine.md`).
- **Project settings.** The prototype keeps them on the runner (`project.conf`, `dotenv`,
  `prepare`). Decided 2026-12-21: they belong to the project definition's `runs` section
  (`prepare`, `env`, `env_template`, `project_name`; `specs/spec-project-definition.md`),
  versioned with the project. Since 2026-12-26 `runq declare` receives them, read at the project's
  default branch (see "Working directory and project settings"). Future work: read them from the
  submitted commit, so that a branch that changes them is tested with its own.

## Open questions (not decided here)

None left. The base support (`SPILLWAY_RUNQ_BASE`) is kept (operator decision, 2026-12-21).

## Tests (`tests/runq.bats`)

No network: `SPILLWAY_RUNQ_SSH` points to `tests/runq-fake-ssh`, which drops the options and hands the
request to `runq-gate` as sshd would. Each test has its own `SPILLWAY_RUNQ_HOME` and source repo. Ids P01-P29
are the 29 checks of the prototype's `tests/test-runq.sh` as of 2026-12-17; B1-B6 the 6 checks
added on 2026-12-18 with the base. None is dropped. S1-S3 were added on
2026-12-22, each with its fix; N1-N4, the same day, cover the former setting names.

| Prototype section | Checks | bats tests |
|---|---|---|
| 1. exit code and output | 2 | P01, P02 |
| 2. snapshot, index intact | 2 | P03, P04 |
| 3. arguments without re-evaluation | 1 | P05 |
| 4. current sub-folder | 1 | P06 |
| 5. dotenv, project.conf, prepare | 1 | P07 |
| 6. exclusion and order, status, waiting message, empty queue | 4 | P08-P11 |
| 7. cancel: 130, next runs, command stopped | 3 | P12-P14 |
| 8. disconnection: 130, command stopped | 2 | P15, P16 |
| 9. owner `kill -9`: orphan stopped, no process left | 2 | P17, P18 |
| 10. timeout 124 | 1 | P19 |
| 11. gate: free command, interactive, injection, path, upload-pack, branch push (husky), no snapshot | 7 | P20-P26 |
| 12. runner unreachable 69 | 1 | P27 |
| 13. history, refs removed | 2 | P28, P29 |
| 13 bis. base: set, merge-base, empty `SPILLWAY_RUNQ_BASE`, missing, invalid, `SPILLWAY_RUNQ_BASE_REF` | 6 | B1-B6 |
| (new) same-size edit in the second of the last index write | 1 | S1 |
| (new) ticket removed under the queue lock | 1 | S2 |
| (new) ticket and refs removed after an internal error | 1 | S3 |
| (new) reading the queue starts no program per ticket | 1 | S4 |
| (new) former names: environment, config file, `project.conf`; settings helper missing | 4 | N1-N4 |
| (new) a command's status told apart from a refusal (2026-12-23) | 2 | E1, E2 |
| (new) settings of the project's definition, by hand and from a client (2026-12-26) | 11 | D1-D11 |
| (new) installed by `bootstrap.sh`: client's name, state folder from the settings, file modes (2026-12-26) | 3 | C1-C3 |

Adaptations: tests no longer share state, so P17-P19 and P26 push their commit first (the
prototype relied on an earlier test), P26 also checks the "snapshot not received" message, P25
also checks that no branch was created, P27 checks that nothing ran, and P28 checks the outcome
column instead of a line count over the whole suite.

## Done when

- `bats scripts/<area>/tests/runq.bats`: 60 tests pass.
- `shellcheck -S warning` clean on `runq/server/runq`, `runq/server/runq-gate`,
  `runq/client/runq-remote`, `tests/runq-fake-ssh`, `tests/runq.bats`.

## Out of scope (later tasks)

- `SPILLWAY_MAX_RUNS`, `cancel` ownership.
