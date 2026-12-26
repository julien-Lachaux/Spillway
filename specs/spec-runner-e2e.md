# Spec: end-to-end tests of a project on a runner

Date: 2026-12-24. Area: crate `crates/spillway-engine/` (scope `engine`), then the future Rust
runner. Related: [`spec-runq.md`](spec-runq.md),
[`spec-project-definition.md`](spec-project-definition.md),
[`spec-container-engine.md`](spec-container-engine.md) (sections 7 and 9),
[`spec-orchestrator.md`](spec-orchestrator.md), the `spillway-env` contract.

## Why

A project's end-to-end tests run against a started application. A runner cannot reach a workspace
of a dev environment, so they cannot run there.

**Operator decision (2026-12-24):** the runner starts its own instance of the application for the
run. No network access from the runner to the dev environments is opened. The extra load on the
runner is accepted.

This is the runner's job in the Rust version. The Bash `runq` is frozen and does not do it.

## The instance

An **instance** is the application of one project, at one commit, started on a runner for one
run. It is built like a workspace (same project commands, same names, same audit, same cleanup)
and differs in that it belongs to a run, has no route and no public URL, and is removed when the
run ends.

### Which runs are end-to-end runs

**Choice of the project coordinator (2026-12-24), reversible, not yet confirmed by the
operator.** The request of a run says what kind it is: `command` (an ordinary run, also what a
request without a kind is) or `e2e`. Nothing is guessed from the argv: an argv equal to
`tests.e2e.command` in a `command` run starts no instance, and an `e2e` run stays one whatever its
arguments. A kind the runner does not know is refused.

### The image of the test run

**Choice of the project coordinator (2026-12-24), reversible, not yet confirmed by the
operator.** The project declares it in `runs.image`, pinned by digest (`project-definition`
spec), read from the run's checkout. Before anything is created, the runner refuses an `e2e` run
of a project that declares no image, or one that is not pinned, and says which field to declare.
This holds with and without `workspace.up`: the tests run in a container either way.

### When an instance starts

A run starts an instance when its kind is `e2e` and the project declares `workspace.up`. Without
`workspace.up` there is no application to start: the tests run without an instance.

### Names

- Slug: `run-<task>`, at most 53 characters, one DNS label. The runner allocates task identifiers
  that fit. A slug already taken by a workspace or another instance of the environment (an
  environment may hold both `dev` and `runner`) is refused.
- Containers, volumes, networks: `ws-<slug>…`, as for a workspace.
- Network: each instance has its own, `ws-<slug>-edge`, given to the project as
  `SPILLWAY_EDGE_NETWORK`, so that a project that follows the contract shares no network with
  another instance or a workspace. The audit does not refuse a container that joins another
  network, as on a dev environment; it does refuse one that takes another's name.

### Commit

The commit is the one submitted to the runner (the snapshot of `runq-remote`, or the branch head
of a pre-push run). The runner checks it out in a **dedicated folder for the run**, not in the
shared per-project working directory, so that no file left by another branch takes part. The
project definition (`workspace.up`, `workspace.down`, `workspace.limits`,
`workspace.timeout_seconds`, `runs.image`) is read from that checkout, as `spillway-env` reads it from a
worktree. The folder is removed with the instance.

### Start

1. Check that the argv of `workspace.up`, and of `workspace.down` when declared, are approved on
   this runner. Otherwise nothing is created (`command_not_approved`).
2. Record the instance (slug, task, project, checkout folder) on disk. Nothing is created before
   the record is written.
3. Create the instance network.
4. Run `workspace.up` as argv, without a shell, from the checkout, with a cleared environment and
   the variables below, within the time limit of the definition capped by the runner's.
5. Audit the containers (below), **also when `up` failed**.
6. Check that a running container of the instance answers to `ws-<slug>-web` on the instance
   network. Then wait until the application answers on that name (from a container on the
   network), with the same time limit as a workspace URL.
7. Run the tests.

| Variable | Value |
| --- | --- |
| `SPILLWAY_WORKSPACE_SLUG` | `run-<task>` |
| `SPILLWAY_WORKSPACE_NAME` | `ws-run-<task>` |
| `SPILLWAY_WORKSPACE_HOST` | `ws-run-<task>-web` |
| `SPILLWAY_WORKSPACE_URL` | `http://ws-run-<task>-web` |
| `SPILLWAY_ENV_NAME` | the runner |
| `SPILLWAY_EDGE_NETWORK` | `ws-run-<task>-edge` |
| `SPILLWAY_CONTAINER_CPUS`, `_MEMORY`, `_PIDS`, `_CAPABILITIES` | as for a workspace |

### Address given to the tests

The tests receive `SPILLWAY_WORKSPACE_URL` and `SPILLWAY_WORKSPACE_HOST`, with the values that
`up` received: `http://ws-run-<task>-web`. The test run is a container (criterion 7) attached to
the instance network. No port is published, no route is written, no proxy is needed, and nothing
is reachable from outside the runner.

The difference with a dev environment: plain HTTP on an internal name, not HTTPS on a public one.
An application that requires HTTPS or a particular host name must accept the values it is given.

## Approval and posture: never weaker than on a dev environment

- **First human validation.** The same rule as `spillway-env project approve`: the operator
  approves the exact argv of `up`, `down` and the test commands, by fingerprint, **on the
  runner**. An approval given on a dev environment does not travel: no client can declare to a
  runner that something was approved. A changed argv needs a new approval. The fingerprint covers
  what it covers on a dev environment: since 2026-12-26, also the content of the files of the
  checkout that the argv names or that `workspace.reads` lists. For an `e2e` run it also covers `runs.image`: the
  image decides what the approved argv does, so another digest needs a new approval.
- **Posture audit.** The function of `spillway-env` (`spillway_engine::workspace::audit`), every
  criterion of section 9 of the container engine spec, 10 and 11 included. A violation stops the
  containers, fails the run (`posture_violation`) and the tests do not start. A missing limit is
  a violation; a limit above the applicable one is a warning.
- **Protected mounts.** At least those of a dev environment, plus the runner's own state: the
  queue, the bare repositories, the working directories of projects and the checkouts of other
  runs. The only folder of these that an instance may mount is its own checkout.
- **Limits of each container.** The project's `workspace.limits`, else the runner's
  `SPILLWAY_WORKSPACE_CONTAINER_*`, else the defaults.
- **The test container** is created by the runner through the engine trait, so it gets the full
  baseline: all capabilities dropped, `no-new-privileges`, CPU, memory and PIDs limits, no engine
  socket.

## Limits and queue

- The instance is part of its run and **occupies the run's slot** (`SPILLWAY_MAX_RUNS`, capped by
  `SPILLWAY_MAX_RUNS_CEILING`). It is not a workspace and does not count in
  `SPILLWAY_MAX_WORKSPACES`.
- It is started when the ticket reaches the head of the queue, never while waiting, and removed
  **before the slot is released**.
- The run's time limit covers the instance's start, the wait, the tests. Removal has its own
  time limit and runs even when the run's is spent.
- The slot bounds the number of instances, not their total size: the number of containers is the
  project's. A per-instance cap is not part of this spec (open question).

## Cleanup

Removal is one operation, the same for every way a run ends, and can be repeated:

1. Run `workspace.down` as argv, if declared, approved and the checkout is still there. A `down`
   that fails, or is no longer approved (it is then not run), is reported and does not stop the
   removal.
2. Remove what is left of the instance: containers, then volumes, then networks
   (`spillway_engine::workspace::cleanup`), then the instance network.
3. **Only when all of that is gone**, remove the checkout, then forget the record.

A container that bears the instance's name but whose labels give it to another is stopped and
never removed, as on a dev environment: a person removes it, and the record stays until then.

| End of the run | What happens |
| --- | --- |
| tests pass or fail | removal, then the slot is released |
| `up` fails, posture violation, application never answers | same; the run fails |
| cancel, client disconnected | the running command's process group is stopped, then removal |
| timeout | same |
| runner process killed, runner rebooted | the record remains: whoever reaps the dead ticket removes the instance before the next run starts; at start-up the runner removes every recorded instance with no live owner |

A removal that fails leaves the record. The runner retries it before starting any instance, and
**starts no new instance while a dead one cannot be removed** (runs without an instance go on).
The failure is reported to the operator with the names of what is left.

Before removal, the runner keeps the last lines of each container in the run's log.

## Secrets

No secret reaches an instance, as on any run: the runner holds no forge token, deploy key or
production `.env`; the command gets a cleared environment with only the variables above;
runner-side `dotenv` files are not part of an instance; `runs.env` and `runs.env_template` hold
non-secret values. An application that needs an external service in its tests declares a local
stand-in in its own `up`.

## What a project declares

For the instance itself, nothing new in the definition. For the test run, `runs.image`:

- `runs.image`, pinned by digest (required);
- `workspace.up` (required) and `workspace.down` (recommended; Spillway removes leftovers either
  way);
- `tests.e2e.command`;
- `workspace.limits` when the environment's values do not suit.

Its commands and tests must:

- name every container, volume and network from `SPILLWAY_WORKSPACE_NAME`, and use
  `SPILLWAY_EDGE_NETWORK` as given;
- serve the web entry point as `SPILLWAY_WORKSPACE_NAME` + `-web` on port 80 of that network;
- apply the `SPILLWAY_CONTAINER_*` limits, publish no port;
- read the address from `SPILLWAY_WORKSPACE_URL` in the tests;
- start from nothing: `up` builds and seeds what the tests need, with no data or service of a dev
  environment.

A project whose workspaces already follow the `spillway-env` contract has only the last two to
check.

## Code

Built now, in `spillway_engine::instance`, with `FakeEngine` and a fake host:

- the names of an instance and the refusal of a taken slug;
- the variables given to the commands;
- `start` (approval, record, network, `up`, audit, a running web entry point on the network)
  and `remove` (`down`, cleanup, network, record), against the engine trait and a `Host` trait that the runner
  implements (approval check, command execution, record);
- the kind of a run (`RunKind`) and the image of an `e2e` run, refused when missing or not pinned
  (`test_image`).

The caller of `start` calls `remove` whatever `start` answers, after keeping the logs.

Left to the Rust runner:

- the checkout, the queue, the slot, time limits, cancel, reaping and the start-up sweep;
- the `Host` implementation: approvals on the runner (the code is in the `spillway-env` binary
  and moves to a library), argv execution, records on disk, protected mount rules;
- the test container and the wait for the application;
- on an environment holding both `dev` and `runner`, `spillway-env` counting instance slugs as
  taken when it names a workspace (today only `Instance::new` refuses the other way round);
- the field that carries the kind in the request of a run, in the Rust protocol (the frozen `runq`
  protocol under `scripts/` carries only a command and does not change);
- calling `test_image` before anything else of an `e2e` run, and giving the image to the test
  container.

## Tests

Unit, with `FakeEngine` and a fake host: nothing is created without approval or without a record;
the variables and the order of the steps; a violation fails the start; the audit runs when `up`
fails; an application that does not join the instance network is refused; removal after each
failure, repeated removal, removal without a checkout; the record stays while something is left;
another instance and workspace are untouched.

The Rust runner adds its own: each row of the cleanup table, and an end-to-end test with Podman on
a throwaway environment.

## Open questions

1. **Confirmation by the operator** of the two choices above (image of the test run, kind of a
   run) and of the approval covering the image.
2. **Where images may be pulled from** (container engine spec, open question 7).
3. **Cap on the size of one instance** (number of containers, or a total of CPU and memory).
