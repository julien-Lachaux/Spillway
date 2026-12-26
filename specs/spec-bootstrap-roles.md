# DRAFT: environment roles in `bootstrap.sh`, restricted keys, runner install

> **Draft, to be validated by the operator before any code.** Written 2026-12-23. An earlier
> version of this spec, dated 2026-12-16, is mentioned in the backlog but is not in the
> repository and was not read: compare the two before validating. The open choices are at the end.

Area: the environment tooling ([scripts/vps-dev-setup/](../scripts/vps-dev-setup/), see its
`CLAUDE.md`). Scope `vps`. Related: [spec-runq.md](spec-runq.md), the
[glossary](../docs/glossary.md).

## Why

`vps/bootstrap.sh` sets up one kind of environment: a `dev` one, with one account whose keys all
get the same options. A runner is completed by hand: the programs of the run queue, `env.sh`, and
one restricted key line per client. A new runner must come out of `bootstrap.sh` with its queue
working, and a second run of `bootstrap.sh` must keep the keys of its clients.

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

### Network tags

One tag per role, so that the network policy can say who reaches whom:
`tag:spillway-env` (every environment, as today), plus `tag:spillway-dev`,
`tag:spillway-runner`, `tag:spillway-orchestrator`. `SPILLWAY_TS_TAG` stays the base tag; the
role tags are added to `--advertise-tags`. The policy itself is not managed by Spillway; the
documentation states the rule it must hold: `dev` reaches `runner` on TCP 22, and `runner`
reaches no `dev` or production environment.

On a machine already joined to the network, `bootstrap.sh` does not change the tags: it prints
the expected list and the operator applies it.

### What each role gets

| Step | `dev` | `runner` | `orchestrator` |
|---|---|---|---|
| Base: packages, account, sshd, firewall, Tailscale | yes | yes | yes |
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

## Restricted keys

### Source files

Root writes `/etc/ssh/authorized_keys/<account>` from source files of root's, never by appending
to the result:

| Source | Holds | Options written by `bootstrap.sh` |
|---|---|---|
| `SPILLWAY_PUBKEY_FILE` (as today) | keys that open a shell | `from="<tailnet>"`, `no-agent-forwarding`, `no-X11-forwarding`, `no-user-rc` |
| `/etc/spillway/runner-clients/<name>.pub` | one run queue client each | `restrict`, `command="<gate>"`, `from="<tailnet or narrower>"` |

`<name>` is the client environment's name (`[a-z0-9-]`, 63 at most).

Rules:

- A source file holds bare public keys (`type base64 [comment]`), `ssh-ed25519` only for run
  queue clients. A line that already has options is refused.
- `from=` of a client may be narrowed by one first line `# from: 100.64.0.10,100.64.0.11`. Every
  address or range must lie inside the tailnet ranges; anything else is refused.
- The same key in two places (two clients, or a client and the shell keys) is refused: sshd
  applies the options of the first matching line.
- `command=` is built by the script from a fixed path. No value from a source file enters it.
- Everything is validated before the file is written; it is written aside, checked with
  `ssh-keygen -l`, then moved. An invalid source leaves the current file untouched.

### Adding and removing a client

Copy or delete the file in `runner-clients/`, then run the key step alone
(`bootstrap.sh keys`, root): it rewrites the key file and does nothing else. Removal cuts new
connections; a run already started is stopped with `runq cancel <task>`.

### Lines added by hand

A runner in service has lines that no source file holds. Before writing, the script compares:
a line of the current file whose key is in no source stops it, and it prints the line. The
operator moves the key into a source file, or passes `SPILLWAY_DROP_UNKNOWN_KEYS=yes`.

## What the `runner` role installs

| Item | Where | Owner |
|---|---|---|
| `runq`, `runq-gate`, `spillway-settings` | `/usr/local/lib/spillway/runq/` (choice 2) | root, 755 |
| `env.sh` | `<runner home>/runq/env.sh` | runner account |
| `queue/`, `repos/`, `work/`, `projects/`, `logs/` | `<runner home>/runq/` | runner account, 700 |
| `spillway-project` | with `spillway-env install` (binaries per role) | root |

- `env.sh` sets `PATH` to the folders of the tools found on the runner (`node`, `pnpm` when
  present): a forced-command session does not read `.bashrc`. It is rewritten only when it starts
  with the script's own marker line.
- Root writes nothing under the runner's home by following the account's paths: the folders and
  `env.sh` are created by a process running as that account.
- **No secret** is put on a runner: no forge token, no deploy key, no production `.env`.
- `runq init <project>` stays manual (or `spillway-env`, later).
- A new location needs a layout migration (area rule). It takes the number after the operator
  account migration, and adopts a runner installed by hand: client lines into `runner-clients/`,
  forced command pointed at the root-owned gate, old programs left in place and listed.

## Dependency

The branch that adds the operator account is not merged. It changes `AllowUsers`, the key files
and who runs root commands. This work starts after it, and keeps its operator key file as it is.

## Tests (`tests/bootstrap.bats`)

Roles parsing and conflicts; the firewall rendered with and without the redirection; key lines
rendered from fixtures and accepted by `ssh-keygen -l`; refusals (options in a source, duplicate
key, `from=` outside the tailnet, unknown line in the current file) leaving the file unchanged;
`env.sh` rendering; a second run changes nothing.

## Done when

On a new machine, `bootstrap.sh` with `SPILLWAY_ROLES=runner` and one client key, then
`runq status` from that client, answers that the queue is empty; the client gets no shell; a
second run changes nothing; bats and `shellcheck -S warning` are clean.

## Also to correct when implementing

The refusal "`runner` cannot be removed while a dev environment is attached" must read the
root-managed key file (or `runner-clients/`), which is where client keys are.

## Out of scope

The orchestrator's own install, `SPILLWAY_MAX_RUNS` above 1, `cancel` ownership, runs in
containers, managing the network policy.

## Open choices

1. **Account that runs the queue.** (a) The existing account (`spillway-agent`); (b) a
   `spillway-runner` account on every runner; (c) a separate account only when the environment
   also has `dev`. **Recommendation: (b).** Runs execute branch code; one account for agents and
   runs lets each change the other's files. It changes how the runner in service is reached, so
   the clients' SSH settings change once.
2. **Where the queue programs live.** (a) `~/runq/bin/`, as `spec-runq.md` says today; (b)
   root-owned under `/usr/local/lib/spillway/runq/`. **Recommendation: (b):** a run cannot then
   change the gate that filters the next connection. It changes the install path of
   `spec-runq.md`, not its client contract.
3. **Role tags.** (a) One tag per role beside the base tag; (b) keep the single tag.
   **Recommendation: (a)**, needed for the rule "`dev` reaches `runner`, not the reverse".
4. **`SPILLWAY_HTTPS_REDIRECT`.** The name comes from the backlog; the meaning given here is a
   proposal. (a) A setting with a per-role default; (b) derived from the roles only.
   **Recommendation: (a).**
5. **Unknown key lines.** (a) Stop; (b) keep them; (c) drop them (today's behaviour).
   **Recommendation: (a).**
6. **Narrowing `from=`.** (a) Tailnet ranges by default, narrower per client; (b) a required
   address per client. **Recommendation: (a):** the key and the gate are the control, and an
   address changes when a machine is rejoined.
7. **Operator workstation as a client.** Same as any client, with its own file.
   **Recommendation: yes**; who may `cancel` another client's run stays with `spec-runq.md`.
