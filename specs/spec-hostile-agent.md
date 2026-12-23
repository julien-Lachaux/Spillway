# Spec: a hostile agent must not act outside its workspace

Date: 2026-12-22. Status: **design, to be validated by the operator**. Areas: environment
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
   the worktree, under the agent account. The approval covers the argv, **not the script or the
   compose file it reads**. An agent edits them in its worktree, asks for `workspace up`, and runs
   code on the environment. This defeats agent containers on its own.
2. **The audit comes after.** Containers have already run when they are inspected. Mounts of
   the account's home, keys, runtime folders and Spillway's folders are violations since
   2026-12-23, read-only ones included, but what ran has already read them. Other writable
   mounts stay advisories. A container that bears neither the workspace's name nor its label is
   not audited, except for the names it takes on the shared network.
3. **The actor is declared.** `--actor operator` is not verified: an agent can approve its own
   commands, or write the approval file.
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

## Recommendation: C and D, in four steps

Each step is useful alone. **Only after step 3 may Spillway claim that an agent cannot leave its
workspace.** Until then, the documentation keeps saying it cannot.

### Step 1: take the trust out of the agent account

- Approvals live in a root-owned folder, readable by all, written only by the operator as root
  (as layout migrations are). `--actor operator` then grants nothing.
- Deploy keys without write access on dev environments (decided on 2026-12-23, for later);
  publication from the workstation (decided: only the workstation pushes, 2026-12-21).
- No runner role for agent-written code on the workstation; no orchestrator key or matrix on an
  environment where shared agents run.
- Agent definitions and overlays are read from the base branch.

### Step 2: the agent in a container

- Created through the engine trait, which cannot express a privileged container, the
  environment's network or an engine socket. Read-only root, all capabilities dropped,
  `no-new-privileges`, limits.
- Mounted: the workspace's worktree, and nothing else writable that outlives it. The Git data
  it needs is **its own clone** (or read-only objects): a shared `.git` folder would let it write
  hooks and configuration that run on the environment.
- Git on the environment never runs in that folder with the folder's configuration or hooks.
- Network: an egress proxy with a list of allowed destinations (model provider, package
  registries); no access to the private network, the environment or other workspaces.
- Only that provider's key, and no other secret.

**The broker.** `spillway-env` outside the container listens on **one Unix socket per
container**, mounted in it. The socket is the identity: the caller's project, workspace and role
come from which socket it used, never from the request. It accepts a short list for that
workspace only (read it, restart it, read its logs, submit its runs) and refuses the rest
(`not_permitted`). Every argument is untrusted: strict schema, size and rate limits, no path.

### Step 3: no project code on the environment

For a project with `agents.isolation = "container"`:

- `workspace.up` no longer runs a free command. The project declares its containers (images or
  build files, ports, volumes inside the workspace), and `spillway-env` creates them through the
  engine trait: a forbidden posture cannot be asked for, instead of being found afterwards.
- Image builds run in a container without secrets.
- Each workspace has its own network; only the proxy joins it.
- Runs run in containers, one per run, with a fresh working folder per branch.

This changes the decision of 2026-12-21 (workspace commands run on the environment): open
question 1. Until then, a stopgap narrows way 1 without closing it: the approval also covers the
content of the files the project lists as read by its commands.

### Step 4: make it the default and check it

- `agents.isolation = "container"` becomes the default; an environment that mixes modes keeps its
  warning, and states that **one shared agent cancels the protection for all**.
- `environment.check` reports each condition (approvals root-owned, no write key, broker, egress).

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

Unit tests cover the broker's permission table (every command times every role, refused by
default). The suite runs against each engine adapter.

## Security notes

- Until step 1, treat an approval as a reminder, not a control.
- Until step 3, an environment running agents on untrusted repositories should hold no key worth
  stealing and no other project.
- The application a workspace serves is itself agent-written: the operator opens it as an
  untrusted site.

## Out of scope

The containerised agents task statement (image, mounts, network details), virtual machines,
signing of commits and releases.

## Open questions for the operator

1. **Project commands.** For isolated projects, replace the free `workspace.up` / `down` by
   containers that `spillway-env` creates from a declaration? *Recommendation:* yes; keep the free
   commands only in `shared` mode, documented as trusting the agent.
2. **Writable mounts outside the worktree.** Make them a posture violation now, instead of an
   advisory? *Recommendation:* yes; volumes of the workspace stay allowed. It is cheap, though it
   only catches an honest mistake while the commands stay free.
3. **Root-owned approvals.** Accept a root action to approve a changed command? *Recommendation:*
   yes; it is rare, and it is the only actor check the shared account allows.
4. **Order with the other work.** Containerise agents before the orchestrator runs unattended?
   *Recommendation:* step 1 before any unattended run; steps 2 and 3 before an untrusted
   repository or a level 5 approval on a shared environment.
5. **Egress list.** Who keeps it? *Recommendation:* the operator, root-owned per environment; a
   project may ask for a destination, never add it.
