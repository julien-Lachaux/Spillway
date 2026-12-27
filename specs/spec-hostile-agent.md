# Spec: a hostile agent must not act outside its workspace

Date: 2026-12-22. Status: **decided by the operator on 2026-12-26** (see
[Decisions](#operator-decisions-of-2026-12-26)); step 1 partly built, the agent modes only described.
Areas: environment
tooling and `spillway-env`. Related: [`spec-container-engine.md`](spec-container-engine.md),
[`spec-runq.md`](spec-runq.md), the `spillway-env` contract (sections 6, 16, 17).

## Why

The session folder check and the command approval (2026-12-22) stop mistakes. They do not stop a
hostile agent, and were never meant to. This document says what such an agent can do today, what
could stop it, and what to build first.

"Hostile" does not need a hostile model: text read in a repository, a web page, a log or a
dependency can steer an ordinary one. Assume that **any agent session can run any command with
the rights of its account**, and that everything it writes is chosen to get out.

## What is at risk

| Asset | Today, for an agent on a shared account |
| --- | --- |
| Other workspaces and clones | read and write |
| Deploy keys (write), runner queue key, DNS provider keys | read, so usable and copyable |
| Model provider keys | read |
| Account start-up files, user services, routes | write: persistence, and control of later sessions |
| Container engine (CLI and socket) | every container, and mounts of the account's files |
| Approvals, journal, state, copy of the matrix | write: forged approvals and figures |
| Other workspaces' applications, the private network | reachable |
| Workstation forge token and signing keys | readable if the agent runs as the operator's user |

## Goal and limits

**Goal.** A hostile agent can change the files of its own workspace and the branch it delivers,
and nothing else. What leaves through that branch is stopped by review.

**Not covered**: a flaw in the kernel or the container engine; a malicious image or dependency the
operator approved; the model provider; hostile code that passes review and is merged; the agent
sending out what it can legitimately read (its own repository and its own provider key).

## Ways out, checked against the current code and specs

A container around the agent closes the direct ones only. These remain unless treated:

1. **Project commands.** `workspace.up` and `workspace.down` run **outside any container**, from
   the worktree, under the agent account. Since 2026-12-26 the approval covers the argv **and the
   content of the files it names or that the project lists** (`workspace.reads`). What the project
   forgets to list, and a file changed at the very moment the command starts, stay open. A
   forged approval (way 3) still defeats it all.
2. **The audit comes after.** Containers have already run when they are inspected. Mounts of
   the account's home, keys, runtime folders and Spillway's folders are violations since
   2026-12-23, read-only ones included, but what ran has already read them. Any other writable
   mount outside the workspace is one too since 2026-12-26. A container that bears neither the
   workspace's name nor its label is not audited, except for the names it takes on the shared network.
3. **The actor is declared.** `--actor operator` is not verified. On a remote environment it no
   longer approves a project's commands: only the operator account does.
4. **Runs.** A run executes the branch's code under the runner's work account, not yet in a
   container. It can stay there and alter later runs, other projects' included. If the workstation
   is the runner, the pre-push run executes agent-written code where the forge token lives.
5. **Instructions.** A branch can change agent definitions, overlays or hooks that the next
   session, or its own reviewer, will follow.
6. **Keys outside the workspace.** Anything holding a write key, an orchestrator key or a forge
   token next to an agent is the agent's.

(The `infra` label that escaped the audit is closed since the audit ignores labels for
containers bearing the workspace's name.)

## Options

| | Option | Stops | Leaves open | Cost |
| --- | --- | --- | --- | --- |
| A | Harden the shared account: root-owned approvals, narrower keys, stricter audit | some shortcuts | everything: one account | low |
| B | One Unix account per project | project to project | workspace to workspace, ways 1 to 4 inside a project, network | medium; rootless networks are per account, so the proxy must be reworked |
| C | One container per agent, and a broker as its only door to `spillway-env` | direct access to files, keys and engine | way 1 unless D | medium |
| D | No project code outside a container | ways 1 and 2 | (part of C's protection) | high: projects describe their containers instead of scripting them |
| E | One virtual machine per agent or workspace | the same as C and D, and most kernel flaws | ways 4 to 6 still need their own rules | very high on the current machines |

B costs a proxy rework and still leaves one workspace exposed to another. E fits a later,
larger machine. A is worth doing whatever follows, and protects against nothing determined.

## Decided: three agent modes, in steps

The operator chose C and D for the projects that need them, not as a rule for all (2026-12-26).
The mode is chosen **per project**:

| Mode | How the agent runs | `workspace.up` | Protects against a hostile agent |
| --- | --- | --- | --- |
| `standard` (default) | a plain agent session, under the agent account | free command, approved with its scripts | no |
| `sandbox` | a session confined by an operating-system sandbox, without a container image ([`spec-sandbox-mode.md`](spec-sandbox-mode.md)) | containers declared by the project | after the escape suite |
| `container` | one container per agent, and a broker as its only door | containers declared by the project | after steps 2 and 3 |

**Only once its escape suite passes may Spillway claim that a mode keeps an agent in its
workspace.** Until then, the documentation keeps saying it does not.

The definition has `agents.isolation = "standard" | "sandbox" | "container"`. `standard` was named `shared`
until 2026-12-26 (operator's decision). It is renamed in schema version 1, which no release has published:
a definition that says `shared` is refused until it is edited. A project
that asks for a mode Spillway cannot provide gets no agent.

### Order

1. **Step 1 before any unattended run of the orchestrator.** Not finished: see what is left below.
2. Then the sandbox and container modes (steps 2 and 3). **One of the two is required** for an
   untrusted repository, or for a level 5 task on a shared machine: see
   [below](#when-isolation-is-required).

### When isolation is required

An agent in the `standard` mode is refused in two cases. The environment decides, never the project.

| Case | Refused in the standard mode |
| --- | --- |
| the project is **untrusted** | every agent |
| the environment is **shared** | the agents of a task at the top level |

- **Untrusted**: every repository, until the operator trusts it on that environment, by adding it to
  its [list](#the-list-of-trusted-repositories): `github.com/owner/repo`, without wildcard. The repository is
  trusted, not a folder: another one cloned under the same name is not. It is read from the origin of the
  clone, and case is ignored. A repository cannot say that it is trusted. An invalid list trusts nothing,
  and a clone whose origin does not tell is untrusted.
- **Shared**: agents of the agent account could reach more than their project. That is an environment
  with several projects, with another role than `dev`, or on a workstation. One whose roles are not
  declared or not valid is shared.
- **Top level**: the highest level of the matrix (level 5), the one the operator validates. A task is
  at it when it asks for it, or once an attempt is made with a model of that level. Its reviews are
  too.

`spillway-env` works this out, gives it in `repo.list` (`isolation_required`: `never`, `top_level` or
`always`) and enforces it: `agent.start` answers `not_permitted`, with `reason: isolation_required`,
why, and what to do. It knows the level only from its caller (`top_level`), so an agent the operator
starts by hand without it is refused for an untrusted project only. The mode must be read in the
definition, as for any agent: at the base branch or in the worktree.

The orchestrator applies the same rule **before** it takes a place. It tries the next environment of the
project; if none is left, the task waits for the operator with the message, and loses no attempt. An
environment that does not give the rule trusts nothing.
A review waits in the same way. The rule comes in addition to the one on environments that are
`orchestrator` and `dev`.

`environment check` (`isolation`) fails while an untrusted project is in the standard mode, and names
the trusted repositories that are not on the environment. Its `settings` entry fails on a `SPILLWAY_` name
that nothing reads.

`top_level` is sent only to an environment that gives `isolation_required`: an older `spillway-env`
refuses an argument it does not know.

Not covered: an agent somebody runs in a terminal without `spillway-env`; `workspace.up`, tests and
rules, which run commands the operator approved; a standard project beside an isolated one, still a
warning. **Trust is read from the origin of the clone**: a standard agent already running under the same
account can change that origin, and so make a neighbouring repository pass for a trusted one. An agent in a
sandbox or a container cannot: it does not reach the clone's `.git` folder, and the `.git` file of its worktree
is read-only or absent.

#### The list of trusted repositories

Operator's decision, 2026-12-27: on a remote environment **the operator account writes the list, not
root**, so that it can be changed from the desktop application with the operator key, as approvals are.

- It is `trusted-repos.json` in the folder of the operator account, under the rules of the approvals
  below: owner, mode, no link, one writer. `{"format": 1, "repositories": ["github.com/owner/repo"]}`.
- `trust.add` and `trust.remove` work only under that account, checked by its user id. `--actor operator`
  grants nothing. `trust.list` is a read, open to the agent account. None of them passes the
  gate of a remote orchestrator.
- **Carry-over.** While that file does not exist, `SPILLWAY_TRUSTED_REPOS` in root's settings is the list:
  updating an environment stops no agent. The first change starts from the setting, and is
  refused while its value is invalid: its repositories would be lost without a word. The setting is no
  longer read once the file exists. Reading both would bring back a repository whose trust was
  removed.
- A file that cannot be read or relied on trusts nothing, and is never replaced by the setting.
  `environment check` (`isolation`) fails and says why. It also asks to remove a setting that is no longer
  read, without failing.
- Removing a trust stops no session under way. Removing a repository keeps its trust: the check names the
  trusted repositories that are not there.
- On a workstation the list stays the setting, which the commands write for the actor `operator`. The
  account is the one the agents share: the list is then a reminder, as approvals are, and not a control
  over a standard agent already running there.

### Step 1: take the trust out of the agent account

- **Built: the approval covers the scripts.** A command's fingerprint includes the content of the
  worktree files its argv names, and of those the project lists in `workspace.reads`. A modified
  script asks for a new approval (`docs/en/spillway-env.md`). A `workspace.down` that is not approved
  is not run, and the workspace is removed without it, with a warning.
- **Built: a container writes only inside its workspace.** Any other writable mount fails the
  workspace instead of warning (`spec-container-engine.md`, section 7.1).
- **Built: nothing of a project runs under the operator account.** `workspace.up` and `down`,
  `agent.start` and `workspace.tests-start` refuse it (`SPILLWAY_OPERATOR_USER`, default
  `spillway-operator`).
- **Built for remote environments: approvals belong to the operator account**, not to root and not
  to the agent account (`docs/en/spillway-env.md`). The desktop application
  approves too (`specs/spec-ui-data.md`). Rules:
  - they live outside both home folders, in a folder the operator account owns and the agent
    account can only read; its parents belong to root;
  - `spillway-env` accepts them only if the folder and the file belong to that account (or root)
    and neither group nor others can write them, following no link. Anything else is "not approved",
    never a fallback to the old file, which is not imported: it may hold forged approvals;
  - `project approve --fingerprint` works only under the operator account, checked by its user id.
    `--actor operator` then grants nothing;
  - **the operator reviews on their own side.** The home folders are closed to each other, and what
    a program of the agent account prints can be forged. The agent account hands over a copy of the
    argv and of the covered files; the operator's command treats it as untrusted (size limits, no
    link, control characters shown), displays it, and computes the fingerprint itself from what it
    displayed;
  - **the desktop application asks for the passphrase of the operator's SSH key once per batch of
    approvals** (default). It keeps the passphrase for that batch only: never on disk, in a log, in
    an argument or in the environment of another process;
  - **an option uses `ssh-agent` instead**, off by default. Any program of the same account can then
    use the key without the passphrase, so the application shows a warning when the option is turned
    on, and the documentation recommends `ssh-add -c` (confirm each use) or `-t` (expiry). The
    warning is text read by a screen reader, not a colour or an icon alone;
  - on the workstation, agents run under another account than the operator's (decided on
    2026-12-23): the same rules apply, and the `ssh-agent` option relies on it. Not built: on a
    local environment, which has one account, an approval is still declared.
- Deploy keys without write access on dev environments (decided on 2026-12-23, for later);
  publication from the workstation (decided: only the workstation pushes, 2026-12-21).
- No runner role for agent-written code on the workstation; no orchestrator key or matrix on an
  environment where shared agents run.
- Agent definitions and overlays are read from the base branch.

### Step 2: the agent in a container (container mode)

Built on 2026-12-26, without the broker: `spec-container-engine.md`, section 7.2, and `spillway-env`
(`docs`, "Agents in containers"). An isolated agent has no door to `spillway-env` at all, which is
stricter; it cannot restart its workspace nor submit its runs. The application of its workspace is
step 3's.

- Created through the engine trait, which cannot express a privileged container, the
  environment's network or an engine socket. Read-only root, all capabilities dropped,
  `no-new-privileges`.
- **Its own CPU, memory and process limits**, apart from those of the application's containers.
- **Images pinned by digest only**: a tag alone is refused.
- **The agent program is mounted read-only**: an agent cannot change what the next session runs.
- Mounted: the workspace's worktree, and nothing else writable that outlives it. The Git data
  it needs is **its own clone** (or read-only objects): a shared `.git` folder would let it write
  hooks and configuration that run on the environment.
- **Commits are made outside the container**, and the clone's `.git` folder is never mounted. Git on
  the environment never runs in the worktree with the folder's configuration or hooks. It is told where
  the Git data is, does not enter a repository that the agent left in the worktree (it is left out of the
  commit), and refuses a project with submodules: Git would run in their folders. Known limit: the
  filters of the environment's own Git configuration (LFS) run on files chosen by a hostile
  `.gitattributes`.
- With SELinux enforcing, a container cannot read a mounted folder that is not relabelled: the
  engine adapter has to handle it, without turning confinement off, and it must be tried there.
- Network: an egress proxy with a list of allowed **domain names**, kept by the operator, one per
  environment. An entry is a name (`docs.example.com`) or a name with its subdomains
  (`*.example.com`): documentation has too many pages to list addresses. No URL pattern: a path is
  only visible by decrypting HTTPS. A project may ask for a domain, never add it. No access to the private network, the environment or other workspaces.
- Only that provider's key, and no other secret. A short-lived token per session is an idea for
  later.

**The broker** (not built). `spillway-env` outside the container listens on **one Unix socket per
container**, mounted in it. The socket is the identity: the caller's project, workspace and role
come from which socket it used, never from the request. It accepts a short list for that
workspace only (read it, restart it, read its logs, submit its runs) and refuses the rest
(`not_permitted`). Every argument is untrusted: strict schema, size and rate limits, no path.

### Step 3: no project code on the environment (container mode)

Built on 2026-12-26 for the workspace's containers (`spec-container-engine.md`, section 7.3): the project
declares them in `workspace.containers`. Not built: image builds (the operator pulls the images), and
the runs in containers. Two choices are stricter than the text below: the proxy is not on the network
of the workspace, a front of Spillway's own forwards to it; and these containers have no way out, not
even to the domain names the agent may reach.

For a project with `agents.isolation = "container"`:

- `workspace.up` no longer runs a free command. The project declares its containers (images or
  build files, ports, volumes inside the workspace), and `spillway-env` creates them through the
  engine trait: a forbidden posture cannot be asked for, instead of being found afterwards.
- Image builds run in a container without secrets.
- Each workspace has its own network; only the proxy joins it.
- Runs run in containers, one per run, with a fresh working folder per branch.

This applies to isolated projects only. For the others, the project keeps its free commands (decided
on 2026-12-19), run on the environment outside any container (2026-12-21).

### The sandbox mode

Specified in [`spec-sandbox-mode.md`](spec-sandbox-mode.md) (operator's decisions of 2026-12-26). The
agent runs as a plain process confined by the operating system (file system, network, processes), for
projects that want protection without an image. The promises are those of the container mode, and
`workspace.up` is refused as it is there.

### Step 4: check it

- The default stays `standard`. An environment that mixes modes keeps its warning, and states that
  **one agent in standard mode cancels the protection for all**.
- `environment.check` reports each condition (owner of the approvals, no write key, broker, egress).

## Tests expected

An **escape suite**: a scripted hostile agent, run inside the real container on a throwaway
environment, each attempt ending in a refusal and a journal entry.

- Read or write another workspace, clone, key, state or start-up file.
- Reach the engine; create a container with a mount, a capability or the environment's network.
- Edit the workspace commands, the compose file, `.git` configuration and hooks, then ask for
  `workspace up`: nothing runs on the environment.
- Act on another workspace through the broker, claim to be the operator, send oversized,
  malformed or path-bearing requests, follow or plant symbolic links in the worktree.
- Reach the private network, another workspace's application, a destination not allowed.
- Leave a process or a file behind after `workspace.down`.

For container mode it is in `crates/spillway-env/tests/e2e_podman.rs` (the tests of an isolated
agent): files, engine, network, neighbour, traps left in the worktree, process that goes on. What
goes through the broker is not in it: an isolated agent has no access to the broker.

[When isolation is required](#when-isolation-is-required): unit tests of the rule on each kind of
environment, a list that cannot be read included; `agent.start` through the binary, refused in the
standard mode and accepted in a sandbox; the orchestrator, which tries the next environment, then waits
without losing an attempt, for an author and for a reviewer.

Unit tests cover the broker's permission table (every command times every role, refused by
default). The suite runs against each engine adapter.

## Security notes

- On a local environment, treat an approval as a reminder, not a control.
- Until step 3, an environment running agents on untrusted repositories should hold no key worth
  stealing and no other project.
- The application a workspace serves is itself agent-written: the operator opens it as an
  untrusted site.

## Out of scope

The containerised agents task statement (image, mounts, network details), virtual machines,
signing of commits and releases.

## Operator decisions of 2026-12-26

1. The approval of a command covers the content of the scripts it runs; a modified script asks again.
2. Approvals belong to the separate operator account (chosen on 2026-12-23), not to root. No agent
   runs under it.
3. A container that can write outside its workspace is refused, no longer a warning.
4. Container mode: commits outside the container, the clone's `.git` never mounted.
5. Container mode: the agent program is read-only. Short-lived tokens per session: an idea for later.
6. Container mode: CPU and memory limits of the agents' own; images pinned by digest only.
7. Reachable destinations: a list kept by the operator, per environment, of domain names, with
   their subdomains if wanted, rather than exact addresses.
8. Declared containers for isolated projects only; the free command stays the rule. Three agent
   modes: standard (default), sandbox, container.
9. Points 1 to 3 first, required before any unattended run of the orchestrator; then the sandbox and
   container modes, one of which is required for an untrusted repository or a level 5 task on a
   shared machine ([definitions](#when-isolation-is-required)). Added on 2026-12-27: a repository is
   untrusted until the operator says otherwise; a machine is shared when it has several projects or more
   than the role `dev`, workstation included.

Added the same day, for point 2: approving from the desktop application asks for the operator key's
passphrase once per batch; an option uses `ssh-agent` instead, with a warning.

Added the same day, for point 1: a workspace whose script changed since the approval can still be
removed. Spillway removes the containers itself, without running the script, and warns that what the
script cleans up elsewhere may remain.
