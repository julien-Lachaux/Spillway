# Environment roles in `bootstrap.sh`, restricted keys, runner install

> Written 2026-12-23, completed 2026-12-26 with the operator's answers (see
> [Decisions](#decisions)). An earlier version dated 2026-12-16, mentioned in the backlog, was not
> found and was not compared.

Area: the environment tooling ([scripts/vps-dev-setup/](../scripts/vps-dev-setup/), see its
`CLAUDE.md`). Scope `vps`. Related: [spec-runq.md](spec-runq.md), the
[glossary](../docs/en/glossary.md).

## Why

`vps/bootstrap.sh` sets up one kind of environment: a `dev` one, with one account whose keys all
get the same options. A runner is completed by hand: the programs of the run queue, `env.sh`, and
one restricted key line per client. Runs execute under the agents' account. A new runner must come
out of `bootstrap.sh` with its queue working, and a second run of `bootstrap.sh` must keep the
keys of its clients.

## Roles

- Roles are `dev`, `runner` and `orchestrator`, cumulative. `sensei` is the local environment
  and is refused by `bootstrap.sh`.
- They are recorded in `/etc/spillway/environment.conf` as `SPILLWAY_ROLES=dev,runner`, the key
  `spillway-env` already reads (root-owned, comma-separated, each role once).
- `bootstrap.sh` takes `SPILLWAY_ROLES` (default `dev`) when it creates the file. When the file
  exists, the file wins; a variable that names other roles stops the script before any change.
  A file without the key gets it added, as `spillway-env setup` does.
- `bootstrap.sh` never removes a role. Removal stays `environment.request-roles`, with its
  refusals.
- `environment.request-roles` may still add `runner`: it declares the role and installs no queue,
  since the update service creates no account and writes no key. `environment.check` then reports
  the queue as not installed, and the operator runs `bootstrap.sh`.

### Accounts

| Account | Setting | Used for |
|---|---|---|
| `spillway-agent` | `SPILLWAY_AGENT_USER` | agents, workspaces, the Spillway client |
| `spillway-operator` | `SPILLWAY_OPERATOR_USER` | the human operator, the only one that can become root |
| `spillway-runner` | `SPILLWAY_RUNNER_USER` | runs, on every environment with the `runner` role |

The runner account (operator decision, 2026-12-26) has no password, no sudo, no `su`, no group in
common with the two others, and a home in mode 700. Its name is recorded in `environment.conf`. The
script refuses a name that is root's, the agents' or the operator's.

- **Login shell `/bin/sh`** (dash), not Bash. Debian builds Bash so that it reads `~/.bashrc` for a
  command run by sshd, forced commands included. A run can write that file, so with Bash it could
  act before the gate on the next connection.
- **sshd**: the account is added to `AllowUsers`, with a `Match User` block that refuses all
  forwarding. Its key file holds run queue clients only: no key opens a shell there.
- **Podman**: runs that start containers need subordinate UID/GID ranges, lingering and the user
  session bus for this account too. `podman-setup.sh` prepares each account whose role needs it,
  the runner's included; today it knows the agents' account only.

### Network tags

One tag per role, so that the network policy can say who reaches whom:
`tag:spillway-env` (every environment, as today), plus `tag:spillway-dev`,
`tag:spillway-runner`, `tag:spillway-orchestrator`. The names are settings, so that tags already in
a policy are reused: `SPILLWAY_TS_TAG` stays the base tag, and `SPILLWAY_TS_TAG_DEV`,
`SPILLWAY_TS_TAG_RUNNER` and `SPILLWAY_TS_TAG_ORCHESTRATOR` name the others. Each must match
`tag:[a-z0-9-]+`. They are added to `--advertise-tags`. The policy itself is not managed by Spillway; the
documentation states the rule it must hold: `dev` reaches `runner` on TCP 22, and `runner`
reaches no `dev` or production environment.

On a machine already joined to the network, `bootstrap.sh` does not change the tags: it prints
the expected list and the operator applies it.

### What each role gets

| Step | `dev` | `runner` | `orchestrator` |
|---|---|---|---|
| Base: packages, agents' and operator accounts, sshd, firewall, Tailscale | yes | yes | yes |
| Runner account | no | yes | no |
| `SPILLWAY_HTTPS_REDIRECT` default | `yes` | `no` | `no` |
| `podman-setup.sh` (separate, run by the operator) | required | required for runs that start containers | no |
| Run queue (below) | no | yes | no |
| Keys for run queue clients | no | yes | no |

With several roles, a step applies when one of them asks for it.

## `SPILLWAY_HTTPS_REDIRECT`

`yes` or `no`. With `yes` the firewall is as today: TCP 443 and 8443 accepted on the tailnet
interface, and 443 redirected to 8443 (from the tailnet and from the machine itself). With `no`
neither port is opened and no redirection rule is written. The value is recorded in
`environment.conf`, so that a re-run without the variable keeps it.

A file without the key means `yes` when the roles include `dev`, else `no`. `verify-access.sh`
checks 443 only when it is `yes`.

A runner therefore has its web ports closed unless the operator opens them (operator decision,
2026-12-26). It shows no workspace, and its end-to-end tests stay on an internal network
([spec-runner-e2e.md](spec-runner-e2e.md)).

## Restricted keys

### Source files

Root writes `/etc/ssh/authorized_keys/<account>` from source files of root's, never by appending
to the result:

| Source | Written for | Holds | Options written by `bootstrap.sh` |
|---|---|---|---|
| `SPILLWAY_PUBKEY_FILE` (as today) | the agents' account | keys that open a shell | `from="<tailnet>"`, `no-agent-forwarding`, `no-X11-forwarding`, `no-user-rc` |
| `/etc/spillway/runner-clients/<name>.pub` | the runner account | one run queue client each | `restrict`, `command="<gate> <name>"`, `from="<tailnet or narrower>"` |
| `/etc/spillway/orchestrator-clients/<name>.pub` | the agents' account (role `dev`) | one remote orchestrator each | `restrict`, `command="spillway-env gate orchestrator <project>..."`, `from="<tailnet or narrower>"` |

`<name>` is the client environment's name (`[a-z0-9-]`, 63 at most).

Rules:

- A source file holds bare public keys (`type base64 [comment]`), `ssh-ed25519` only for run
  queue clients. A line that already has options is refused.
- `from=` of a client may be narrowed by one first line `# from: 100.64.0.10,100.64.0.11`. Every
  address or range must lie inside the tailnet ranges; anything else is refused.
- The same key in two places (two clients, or a client and the shell keys) is refused: sshd
  applies the options of the first matching line.
- `command=` is built by the script from a fixed path and the client's name, which comes from the
  file name and is checked against the pattern above. Nothing from the content of a source file
  enters it, with one exception: the projects of a remote orchestrator, from its line
  `# projects:`, each checked against `[<group>/]<project>` (letters, digits, `.`, `_`, `-`).
- Everything is validated before the file is written; it is written aside, checked with
  `ssh-keygen -l`, then moved. An invalid source leaves the current file untouched.

The operator's key file is written as the operator account branch does, and is not changed here.

### The client's name

The gate passes the name it was given to `runq`, which records it in the ticket and the history in
place of the network address. Two things need it:

- `run.list` promises in `source` the environment that sent the run, and has only its address;
- only the client that submitted a run, or a `sensei`, may cancel it (operator decision,
  2026-12-21, [spec-runq.md](spec-runq.md)). The check itself stays with that spec.

A gate called without a name (a runner installed by hand) keeps the address.

### Adding and removing a client

Copy or delete the file in `runner-clients/`, then run the key step alone
(`bootstrap.sh keys`, root): it rewrites the key file and does nothing else. In the file of the
agents' account it only replaces the lines of the orchestrators: the source of the keys that open a
shell is not kept on the machine. Removal cuts new
connections; a run already started is stopped with `runq cancel <task>`.

### Lines added by hand

A runner in service has lines that no source file holds. Before writing, the script compares:
a line of the current file whose key is in no source stops it, and it prints the line. A line in
the exact form this script writes for a client is not one of them: its client was removed. The
operator moves the key into a source file, or passes `SPILLWAY_DROP_UNKNOWN_KEYS=yes`.

## What the `runner` role installs

| Item | Where | Owner, mode |
|---|---|---|
| `runq`, `runq-gate`, `spillway-settings` | `/usr/local/lib/spillway/runq/` | root, 755 |
| State of the queue (`SPILLWAY_RUNQ_HOME`) | `/var/lib/spillway/runq/` | root, 755 |
| `env.sh` | in it | root, 644 |
| `queue/`, `logs/`, `history.tsv` | in it | runner account, group of the agents' account, read-only for it (folders 2750, files 640) |
| `repos/`, `work/`, `projects/` | in it | runner account, 700 |
| `spillway-project` | with `spillway-env install` (binaries per role) | root |

- **The agents' account reads the queue, and changes nothing in it.** `spillway-env` runs under
  that account: `run.list`, `run.output` and the refusals of `environment.request-roles` and
  `request-limit` need the queue, the history and the logs. `runq` runs with `umask 027`. The logs
  hold the output of project code, so an agent of this environment can read them; `projects/`,
  which may hold a `dotenv`, stays closed.
- `SPILLWAY_RUNQ_HOME` is recorded in `environment.conf`. `runq`, `runq-gate` and `spillway-env` all
  read it there, not from a path in a home folder.
- **A queue that cannot be read is never an empty queue.** With the `runner` role, a missing or
  closed folder is an error for `run.list`, and refuses the removal of the role. Today a missing
  folder counts as no run.
- `env.sh` sets `PATH` to the folders of the tools found on the runner (`node`, `pnpm` when
  present), since no start-up file is read. Only folders that the runner account cannot write are
  put there. It is rewritten only when it starts with the script's own marker line.
- Root creates the folders above under `/var/lib/spillway`, a path no other account can write, and
  never follows a path inside a folder of the runner account.
- **No secret** is put on a runner: no forge token, no deploy key, no production `.env`.
- A project is declared by the first `workspace up` of a client ([spec-runq.md](spec-runq.md)); nothing
  to do on the runner.
- A new location needs a layout migration (area rule): `0006-runner-account.sh`. It adopts a runner installed by hand: runner account created, client lines
  moved from the agents' key file into `runner-clients/`, bare repositories and project settings
  copied, old programs and folders left in place and listed. It refuses to start while a run is
  queued. Each client then changes the user of its SSH alias once
  (`SPILLWAY_RUNQ_RUNNER_USER` of `runq-client-setup.sh`).

## Dependency

The branch that adds the operator account is not merged. It changes `AllowUsers`, the key files
and who runs root commands. This work starts after it, and keeps its operator key file as it is.
`AllowUsers` then names three accounts: whatever rewrites that line must keep the runner's.

## Tests (`tests/bootstrap.bats`)

Roles parsing and conflicts; the firewall rendered with and without the redirection; key lines
rendered from fixtures and accepted by `ssh-keygen -l`; refusals (options in a source, duplicate
key, `from=` outside the tailnet, unknown line in the current file) leaving the file unchanged;
`env.sh` rendering; a second run changes nothing. Also: the runner account's name refused when it is
another account's; its shell; `AllowUsers` and its `Match` block; tag names read from the settings;
modes of the queue folders.

In `spillway-env` (Rust): `run.list`, `run.output` and `request-roles` with the state folder read from
the settings, and with a folder that is missing or closed. In `tests/runq.bats`: the client's name in
the ticket and the history, and a gate called without one.

## Done when

On a new machine, `bootstrap.sh` with `SPILLWAY_ROLES=runner` and one client key, then `runq
status` from that client, answers that the queue is empty; the client gets no shell; a run cannot
write the files of the agents' account, the gate or `env.sh`; `spillway-env run list` shows the
run under the agents' account; no web port is open; a second run changes nothing; bats and
`shellcheck -S warning` are clean.

## Also to correct when implementing

The refusal "`runner` cannot be removed while a dev environment is attached" must read the
key file of the runner account (or `runner-clients/`), which is where client keys are.
`spec-runq.md` takes the new locations of the programs and of the state.

## Out of scope

The orchestrator's own install, `SPILLWAY_MAX_RUNS` above 1, `cancel` ownership, runs in
containers, managing the network policy.

## Decisions

By the operator, 2026-12-26:

1. **Runs execute under a separate account** on every runner, whether or not it is also `dev`. One
   account for agents and runs lets each change the other's files.
2. **One network tag per role**, beside the base tag, with configurable names. Needed for the rule
   "`dev` reaches `runner`, not the reverse".
3. **Web ports closed by default on a runner**, with a setting (`SPILLWAY_HTTPS_REDIRECT`) to open
   them.

Kept from the draft, open to change:

4. The queue programs are root-owned, so that a run cannot change the gate that filters the next
   connection.
5. An unknown key line in the current file stops the script.
6. `from=` is the tailnet ranges by default, narrower per client: the key and the gate are the
   control, and an address changes when a machine is rejoined.
7. The operator's workstation is a client like any other, with its own file.
