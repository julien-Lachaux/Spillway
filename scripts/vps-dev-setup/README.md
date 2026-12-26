# vps-dev-setup

Bash tooling that sets up and runs a **Spillway remote dev environment**: an always-on
Debian 13 VPS with no inbound public port, where agents and the human operator each have
their own locked-down user, and where every Git branch gets its own isolated workspace (app +
database) at `https://<slug>.dev.<your-domain>`.

It follows the "remote dev server" pattern (private network, zero open ports, one
workspace per branch), adapted to Spillway's decisions:

| Usual setup | Here | Why |
|---|---|---|
| Tailscale SSH | OpenSSH on the Tailscale interface | Root-owned authorized keys, per-key options, independent of the Tailscale account |
| K3s + ingress controller | Rootless Podman + Traefik | Isolation decision: Podman. `podman kube play` keeps K3s possible later |
| Ingress that discovers apps | Traefik file provider (one route file per workspace) | No Podman socket exposed to Traefik |
| Cloudflare Tunnel + Cloudflare DNS | OVH DNS + Tailscale | No DNS migration; a free Cloudflare cert does not cover `*.dev.<domain>` |

The full plan, decisions and lessons learned live in the Spillway project docs
(`claude/plan-setup-vps-dev.md`, `contexte.md`). This README is the practical summary.

**Vocabulary.** The machine is the *environment*; each branch of a project runs in a *workspace*
(worktree, running app, URL). See [docs/en/glossary.md](../../docs/en/glossary.md). `spillway-env` is
the CLI of the environment; its `workspace` subcommands manage the workspaces.
`environment.conf` is the machine's file.

## Layout

| Path | Runs where, as whom | Content |
|------|---------------------|---------|
| `vps/` | on the VPS, as **root** | `bootstrap.sh`, `podman-setup.sh` |
| `agent/` | on the VPS, as **spillway-agent**; installed in `/usr/local/lib/spillway/setup/` | `traefik-setup.sh`, `git-identity-setup.sh`, `runq-client-setup.sh` (run by `spillway-env setup`, the last one when a runner is given), `claude-agent-setup.sh` (run by hand) |
| `bin/` | installed in `/usr/local/bin` on the VPS | `repo-add.sh`, `spillway-env.sh`, `spillway-group.sh`, `spillway-git-identity.sh`, `spillway-migrate.sh`, `spillway-update.sh`, `claude-trust.sh`, and `spillway-settings.sh`, the library they read their settings with |
| `client/` | on the operator's workstation | `spillway-agent-run.sh`: starts an agent with the read-only GitHub token only (see [docs/en/agents-github-readonly.md](../../docs/en/agents-github-readonly.md)) |
| `migrations/` | installed in `/usr/local/lib/spillway/migrations/` on the VPS | `NNNN-<name>.sh` layout migrations, applied by `spillway-migrate` (root) |
| `runq/` | `server/`: on a runner, as the runs' account, installed in `/usr/local/lib/spillway/runq/`; `client/`: on dev environments and the operator workstation | run queue for heavy runs (`runq`, `runq-gate`, `runq-remote`), see [specs/spec-runq.md](../../specs/spec-runq.md) |
| `verify/` | from a client on the Tailnet, except `verify-workspaces.sh` (on the VPS, installed in `/usr/local/lib/spillway/verify/`) | `verify-access.sh`, `verify-podman.sh`, `verify-http.sh`, `verify-workspaces.sh` |
| `tests/` | anywhere with `bats` | unit and lifecycle tests |
| `skills/spillway-workspace/` | `~/.claude/skills/` on the VPS | agent skill for `spillway-env workspace` |
| `ssh_config.snippet` | client `~/.ssh/config` | `Host dev-server-1` block (put your own name) |

## Prerequisites

- A fresh **Debian 13 (trixie)** VPS with root access and a provider console (VNC or
  similar) as fallback access. Test the console before closing public SSH.
- A **Tailscale** account. Declare `tag:spillway-env` and the tag of each role you use in `tagOwners`
  in the tailnet policy (see [Roles and network tags](#roles-and-network-tags)): `tailscale up`
  refuses a tag that is not declared. Tagged nodes have key expiry disabled.
- A domain whose DNS zone is hosted by **OVH**, and an OVH API key restricted to `POST` and
  `DELETE` on `/domain/zone/<your-domain>/*` only (application key, application secret,
  consumer key). The key is prompted for by `traefik-setup.sh` and never stored in this
  repo.
- On the client: an SSH key pair dedicated to the VPS (e.g. `~/.ssh/spillway_vps`, never
  copied to the VPS), `tailscale`, `ssh`, `curl`, `openssl`.
- On the client, a **second** key pair for the operator account, **with a passphrase** (agents may
  run on the workstation): `ssh-keygen -t ed25519 -f ~/.ssh/spillway_operator`. Never load it in an
  ssh-agent that agents can reach.

### Site values

Personal values are never committed. Three are **required** (`bootstrap.sh` refuses to run
without them):

- `SPILLWAY_ENV_NAME`: the name of this environment, e.g. `dev-server-1` (lowercase letters, digits
  and dashes). Printed by `spillway-env name` and passed to the project hooks.
- `SPILLWAY_DEV_DOMAIN`: the dev domain, e.g. `dev.example.com` (workspaces are
  `<slug>.$SPILLWAY_DEV_DOMAIN`). Used by `traefik-setup.sh`, `spillway-env`, `verify-http.sh`,
  `verify-workspaces.sh`.
- `SPILLWAY_OPERATOR`: the operator's name, shown in every commit made on the VPS. Used by
  `spillway-git-identity`.

On the VPS they live in the root-owned `/etc/spillway/environment.conf`, which
`bootstrap.sh` creates (see [Limits and settings](#limits-and-settings)). `SPILLWAY_DEV_DOMAIN` and
`SPILLWAY_OPERATOR` exported in the environment override the file; nothing needs to be
exported in `.bashrc` any more.

Three more have no default, and are not in that file. The script that needs one stops at once and
names it:

- `SPILLWAY_TS_HOSTNAME`: the machine's host name, also its name on the tailnet. Used by
  `bootstrap.sh`, which sets it at **every** run: on an existing machine, give the current name
  (`hostname`).
- `SPILLWAY_DNS_RESOLVERS`: the authoritative DNS servers of the zone, as `<server>:53` separated
  by spaces (`dig +short NS <your-domain>`). Used by `traefik-setup.sh`, so by `spillway-env setup`.
- `SPILLWAY_HOST`: the environment's SSH host. Used on the client by `verify-access.sh`,
  `verify-podman.sh` and `verify-http.sh`.

On the client, export `SPILLWAY_HOST`, and `SPILLWAY_DEV_DOMAIN` for `verify-http.sh`. Other
variables have generic defaults at the top of each script (`SPILLWAY_AGENT_USER`, etc.).

**Names.** Every setting, in a file or in the environment, is named `SPILLWAY_<NAME>`. Before
2026-12-22 most had no prefix (`DEV_DOMAIN`, `MAX_WORKSPACES`, `RUNQ_HOST`...). A former name still
works when the new one is not set, with a warning on stderr; when both are set, the new one wins.
Migration 0004 renames them in the settings files (see
[Updating the tooling](#updating-the-tooling-root-on-the-vps)).

A script copied alone to a machine needs `bin/spillway-settings.sh` next to it; it stops at once
otherwise.

## Install, phase by phase

Every setup script is idempotent: re-running it is safe and converges to the same state.
Always become root with **`/bin/su -`**, never a plain `su`: without the dash, root keeps
the agent's `PATH`.

### The files root runs

Root never runs or installs a file from a folder the agents' account can write.

- **First run of `bootstrap.sh`** (that account does not exist yet): copy the files straight to
  root, with the provider's root access.
- **Afterwards**, take them from a hashed archive made on the workstation, from a ref you chose:

  ```bash
  # workstation, from the Spillway repo:
  git archive <ref> scripts/vps-dev-setup > spillway-tools.tar
  sha256sum spillway-tools.tar     # note the hash
  scp spillway-tools.tar dev-server-1-operator:
  ```

  Then, as root, copy it, check the copy and unpack it in a new folder of root's. The
  commands are chained: if one fails, stop there.

<!-- root-files -->

```bash
dir=$(mktemp -d /root/spillway-setup.XXXXXX) &&
  cp /home/spillway-operator/spillway-tools.tar "$dir/tools.tar" &&
  echo "<hash>  $dir/tools.tar" | sha256sum -c - &&
  tar -xf "$dir/tools.tar" -C "$dir" --no-same-owner &&
  cd "$dir/scripts/vps-dev-setup"
```

### Phases 1 and 2: system, SSH access, Tailscale (root, on the VPS)

With the provider's root access, copy `vps/bootstrap.sh`, `bin/spillway-settings.sh` and the client
and operator **public** keys to root's folder on the VPS (see [The files root runs](#the-files-root-runs)), then as root:

```bash
export SPILLWAY_ENV_NAME=dev-server-1 SPILLWAY_DEV_DOMAIN=dev.<your-domain> SPILLWAY_OPERATOR="<Your Name>"
export SPILLWAY_TS_HOSTNAME=dev-server-1
SPILLWAY_PUBKEY_FILE=/root/spillway_vps.pub SPILLWAY_OPERATOR_PUBKEY_FILE=/root/spillway_operator.pub bash bootstrap.sh
```

It upgrades the system and enables unattended upgrades, rotates the root password once,
creates `spillway-agent` and `spillway-operator` (see [Operator account](#operator-account)), installs root-owned authorized keys limited to Tailscale
addresses, joins the tailnet, installs the nftables firewall, hardens sshd, and enables
cgroup delegation and lingering for the agent. It also creates
`/etc/spillway/environment.conf` when it is missing. In an existing file it only adds or updates the
settings of the [roles](#roles-and-network-tags); every other line is kept.
Optional variables: `SPILLWAY_ROLES` (default `dev`), `SPILLWAY_HTTPS_REDIRECT`, `SPILLWAY_TS_AUTHKEY`,
`SPILLWAY_TS_TAG`, `SPILLWAY_TS_TAG_DEV`, `SPILLWAY_TS_TAG_RUNNER`, `SPILLWAY_TS_TAG_ORCHESTRATOR`,
`SPILLWAY_AGENT_USER`, `SPILLWAY_RUNNER_USER` (default `spillway-runner`), `SPILLWAY_OPERATOR_USER`
(default `spillway-operator`), `SPILLWAY_SU_GROUP`,
`SPILLWAY_MAX_WORKSPACES` (default 4, used only when the file is created).

**Keep this root session open.** Add `ssh_config.snippet` to the client `~/.ssh/config`,
then from the client log in with `ssh dev-server-1-operator`, check that `/bin/su -` works, and run:

```bash
export SPILLWAY_HOST=dev-server-1
verify/verify-access.sh                                     # Tailnet checks
SPILLWAY_PUBLIC_IP=<public IPv4 of the VPS> verify/verify-access.sh  # + public exposure checks
```

Once it passes and the provider console works, close public SSH (same variables, still exported):

```bash
SPILLWAY_ALLOW_PUBLIC_SSH=no SPILLWAY_PUBKEY_FILE=/root/spillway_vps.pub \
  SPILLWAY_OPERATOR_PUBKEY_FILE=/root/spillway_operator.pub bash bootstrap.sh
```

### Roles and network tags

`SPILLWAY_ROLES` says what the environment is for: `dev`, `runner`, `orchestrator`, or several,
separated by commas. It is read on the first run and recorded in `environment.conf`. After that the
file wins: a variable that names other roles stops the script before any change. To add a role
later, edit the file as root (or use `spillway-env environment request-roles`), then run
`bootstrap.sh` again. The script never removes one.

| | `dev` | `runner` | `orchestrator` |
|---|---|---|---|
| Account of the runs, run queue, keys of its clients | no | yes | no |
| Web ports on the tailnet (`SPILLWAY_HTTPS_REDIRECT`) | open | closed | closed |
| `podman-setup.sh` | required | for runs that start containers | not needed |

With several roles, one that asks for something is enough. `SPILLWAY_HTTPS_REDIRECT=yes` or `no`
replaces the default of the web ports, and is recorded too.

Each environment joins the tailnet with the base tag and one tag per role, so that your policy can
tell them apart. `SPILLWAY_TS_TAG`, `SPILLWAY_TS_TAG_DEV`, `SPILLWAY_TS_TAG_RUNNER` and
`SPILLWAY_TS_TAG_ORCHESTRATOR` replace the names `tag:spillway-env`, `tag:spillway-dev`,
`tag:spillway-runner` and `tag:spillway-orchestrator`, to reuse tags you already have. Spillway does
not manage the policy. It must let `dev` reach `runner` on TCP 22, and **never let `runner` reach a
`dev` or production environment**: a run executes any code a client sends. For example:

```json
"tagOwners": {
  "tag:spillway-env": ["autogroup:admin"],
  "tag:spillway-dev": ["autogroup:admin"],
  "tag:spillway-runner": ["autogroup:admin"]
},
"grants": [
  { "src": ["autogroup:admin"], "dst": ["tag:spillway-env"], "ip": ["tcp:22", "tcp:443"] },
  { "src": ["tag:spillway-dev"], "dst": ["tag:spillway-runner"], "ip": ["tcp:22"] }
]
```

A policy only adds permissions: also check that no wider rule, such as the default one that allows
everything, or one whose source is `tag:spillway-env`, applies to a runner.

On a machine that is already on the tailnet the script does not change the tags. It prints the list
to set in the admin console.

### Phase 3: rootless Podman, swap (root, on the VPS)

```bash
ssh dev-server-1-operator
/bin/su -
# in the verified folder, see "The files root runs"
bash vps/podman-setup.sh    # SPILLWAY_SWAP_SIZE_GB=4 by default
```

It prepares the agents' account for the `dev` role, and the account of the runs for the `runner`
role. Run it after `bootstrap.sh`, again if a role was added.

From the client: `verify/verify-podman.sh` (rootless, CPU / PID / memory limits enforced,
swap active).

### Phase 4: HTTPS entry point (OVH DNS + Tailscale + Traefik)

1. **DNS** in the OVH zone: `*.dev` as **A** and **AAAA** records pointing to the
   **Tailscale** addresses of the VPS (`tailscale ip` on the VPS). Outside the Tailnet these
   addresses are not routable. The OVH "subdomain" field expects a **relative** name
   (`*.dev`): a full name without a trailing dot gets the zone appended twice.
2. **Traefik**, as `spillway-agent`, with a TTY (it prompts once for the three OVH keys and
   stores them as Podman secrets):

   ```bash
   scp agent/traefik-setup.sh bin/spillway-settings.sh dev-server-1:
   ssh -t dev-server-1 SPILLWAY_DEV_DOMAIN=dev.<your-domain> \
     SPILLWAY_DNS_RESOLVERS="'<server>:53 <server>:53'" bash traefik-setup.sh
   ```

   Once the tooling is installed (phase 5), `spillway-env setup` runs this script again when
   needed. `SPILLWAY_DNS_RESOLVERS` is required: the zone's own servers, since public resolvers may
   answer `REFUSED` from a VPS. Optional variables: `SPILLWAY_ACME_EMAIL`,
   `SPILLWAY_ACME_STAGING=yes` (test certificates). Follow the certificate request with
   `journalctl --user -u traefik.service -f`.
3. From the client:

   ```bash
   SPILLWAY_PUBLIC_IP=<public IPv4> SPILLWAY_PUBLIC_IP6=<public IPv6> verify/verify-http.sh
   ```

If HTTPS gives "connection refused" on 443, the 443 → 8443 redirect is missing: re-run the
current `bootstrap.sh`, from the [verified folder](#the-files-root-runs).

### Phase 5: one branch = one workspace

As root on the VPS, bootstrap the updater by hand **once** (root-owned, so agents
cannot modify the tools), from the [verified folder](#the-files-root-runs):

```bash
install -m 755 bin/spillway-update.sh /usr/local/bin/spillway-update
install -d -m 755 /usr/local/lib/spillway/migrations
install -m 755 migrations/*.sh /usr/local/lib/spillway/migrations/
```

From then on, every update goes through `spillway-update` with a hashed archive — see
[Updating the tooling](#updating-the-tooling-root-on-the-vps).

The cap on simultaneous workspaces is `SPILLWAY_MAX_WORKSPACES` in the root-owned
`/etc/spillway/environment.conf` (default 4). See [Limits and settings](#limits-and-settings).

As `spillway-agent` on the VPS, once `spillway-update` has run (it also installs the agent
skill):

```bash
# Traefik (as in phase 4, idempotent), then the commit e-mail per forge: a dedicated alias
# on your own domain, verified on each forge
SPILLWAY_DNS_RESOLVERS="<server>:53 <server>:53" \
SPILLWAY_GITHUB_EMAIL=spillway-agent@<your-domain> \
SPILLWAY_GITLAB_EMAIL=spillway-agent@<your-domain> spillway-env setup

# Claude Code: auto mode, allowlist, claude-trust (see "Claude Code config of the agent account")
bash /usr/local/lib/spillway/setup/claude-agent-setup.sh   # --dry-run to print the merged settings first

# End-to-end check (verify-workspaces.sh)
spillway-env setup --check
```

`spillway-env setup` covers the agent side only and never escalates: the root side stays in
`vps/bootstrap.sh` and `vps/podman-setup.sh`.

`verify-workspaces.sh` starts two workspaces of a throwaway demo project (each with its own
PostgreSQL), checks both over HTTPS with the wildcard certificate, checks that their
databases are independent and unreachable from `edge`, that `up` is idempotent, then tears
them down and checks nothing is left and the branches are kept.

Tools installed in the agent's home (e.g. `~/.local/bin`) must be added to `PATH` **at the
top** of `~/.bashrc`: Debian's `.bashrc` returns early for non-interactive SSH commands.
Never link agent-writable binaries into `/usr/local/bin`.

### Updating the tooling (root, on the VPS)

The tooling is installed from a hashed archive produced on the operator's workstation
from a ref they chose — never from a folder the agent can write:

```bash
# workstation, from the Spillway repo:
git archive <ref> scripts/vps-dev-setup > spillway-tools.tar
sha256sum spillway-tools.tar     # note the hash
scp spillway-tools.tar dev-server-1-operator:
# VPS, as root (ssh dev-server-1-operator, then /bin/su -):
spillway-update /home/spillway-operator/spillway-tools.tar --sha256 <hash>
```

`spillway-update` checks the hash before reading any archive content, extracts into a
fresh root-owned temporary directory, installs `bin/*.sh` into `/usr/local/bin`,
replaces `/usr/local/lib/spillway/migrations/`, `setup/` (the `agent/` scripts), `verify/`
(`verify-workspaces.sh`) and `runq/client/` (`runq-remote`) as a whole, updates the programs of the
run queue in `/usr/local/lib/spillway/runq/`, copies `skills/*` into the
agent's `~/.claude/skills/`, records the hash and date in `/etc/spillway/tools-version`,
and ends with `spillway-migrate status`. Running the same archive twice changes nothing.
A `layout-version` that is missing, empty or not a number is (re)initialised; both files
are written atomically (temporary file in the same folder, then `mv`).

**Layout version and migrations.** The machine's layout version lives in
`/etc/spillway/layout-version` (root-owned, readable by the agent). After an update the
layout commands (`repo-add`, `spillway-env`) refuse to run — exit code 3 — until the
operator applies the pending migrations:

```bash
spillway-migrate status    # current vs expected version, pending migrations
spillway-migrate plan      # plan of every pending migration, changes nothing
spillway-migrate check     # dependencies (`# requires:` header) and preconditions
spillway-migrate apply     # checks, full plan, confirmation (TTY required), journal
spillway-migrate log       # /var/log/spillway/migrations.log
```

`apply` is interactive only (there is no `--yes`): agents must not migrate unattended.
It runs `check` first: a missing command (e.g. `python3` for migration 0002) or a failed
precondition stops it before anything changes. Migrations run with a clean environment.
The lock is `/run/spillway/spillway-migrate.lock`; `spillway-migrate` creates
`/run/spillway` (root, 755) and refuses to run if it exists with another owner or is
group/other-writable. Migration 0002's plan warns that each live workspace whose worktree
moves is restarted by running the project's own hook (code from the project's repository) as
the agent user: review those hooks before confirming.

**Migration 0003** (workspaces) needs some preparation:

1. In each project with a live workspace, rename the hook `env.sh` in `.spillway/` to
   `workspace.sh`, read the `SPILLWAY_WORKSPACE_*` variables in it (see the project contract
   below) and commit, on every branch that has a workspace. The migration refuses otherwise.
2. Have the environment name, the dev domain and the operator name at hand: they are asked
   for when `environment.conf` lacks them (today's values of the last two are the exports in
   the agent's `~/.bashrc`, which the migration then removes, keeping a backup).
3. Export what you want to keep from the workspaces' databases: every live workspace is
   recreated under its new name, with an **empty database**. Worktrees and branches are not
   touched.

A project hook that fails to start is reported and does not stop the migration: run
`spillway-env workspace up <project> <branch>` afterwards. An interrupted migration is safe to
run again.

**Migration 0004** (setting names) renames the former keys to `SPILLWAY_<NAME>` in
`/etc/spillway/environment.conf` and, as the agent, in `~/.config/spillway/environment.conf`,
`~/.config/runq/config` and, on a runner, `~/runq/projects/*/project.conf` (`RUNQ_BASE_REF` only:
the other variables belong to the project). Values, comments and other keys are not touched; each
changed file is first copied to `<file>.bak-spillway-<date>-<pid>`. `check` refuses, before any
change:

- a file that holds a former name and a line that is not a plain `KEY=value` (the message gives the
  line number): fix it by hand;
- an installed `~/.local/bin/runq-remote` or `~/runq/bin/runq` that predates the new names, because
  no update replaces these copies. Reinstall them first: the message gives the command for
  `runq-remote`; for a runner see [Run queue](#run-queue-link-an-environment-to-a-runner).

`plan` also names the shell files (`~/.bashrc`, `~/.profile`, `~/runq/env.sh`) that set a former
name: edit those by hand. On a machine without `spillway-migrate` (operator's workstation, runner),
run the agent part alone, as the account concerned:

```bash
bash migrations/0004-spillway-prefix.sh agent-check
bash migrations/0004-spillway-prefix.sh agent-plan
bash migrations/0004-spillway-prefix.sh agent-apply
```

**Migration 0005** (operator account) moves root access from `spillway-agent` to a new account. Read
[Operator account](#operator-account) before applying it: it asks for the new account's public key,
then waits for you to confirm from a second session.

**Migration 0006** (account of the runs) only concerns a runner whose run queue was installed by
hand under `spillway-agent`; elsewhere it does nothing. It creates the account of the runs, copies
the repositories and the settings of the projects to `/var/lib/spillway/runq`, and moves the key of
each client to `/etc/spillway/runner-clients/`, asking for the name of each. It refuses to start
while a run is queued, and the clients keep their former way in until its last step. The old
`~/runq` stays in place. Afterwards:

1. on each client, run the [link script](#run-queue-link-an-environment-to-a-runner) again with
   `SPILLWAY_RUNQ_RUNNER_USER=spillway-runner`: until then its runs fail with code 69;
2. on the runner, run `bootstrap.sh` (firewall and tools of the runs), then `podman-setup.sh` if runs
   start containers;
3. once every client works, delete `~/runq` in the home of `spillway-agent`.

`spillway-migrate` and `spillway-update` ignore every environment override (paths, `PATH`,
agent user) unless `SPILLWAY_TEST_MODE=1` is set, which only the bats suite does; under
that switch `SPILLWAY_ALLOW_NON_ROOT=1` lets them run as non-root. `SPILLWAY_ALLOW_ROOT=1`
is a different switch, for the agent tools (`spillway-env`) only.
The version is written after each successful migration, so a failure leaves the machine at
the last good version. Read-only commands (`spillway-env name`, `info`, `workspace ls`,
`workspace stats`, and `repo-add --list`) still answer, with a warning on stderr.

## Day-to-day usage (as spillway-agent, on the VPS)

### `repo-add`: give the VPS access to a repo

```bash
repo-add git@github.com:<owner>/<repo>.git [--group <group>]   # or https://..., GitLab subgroups supported
repo-add --list                                                 # one line per project: <project>|<group>/<project> + SSH alias
```

Generates one deploy key per repo and a dedicated SSH host alias, prints the key and waits
while you add it on the forge ("Allow write access" if needed), checks read access, clones
into `<root>/[<group>/]<project>/repo` (root: `SPILLWAY_ROOT`, default `~/spillway`), creates
the project's `worktrees/` and `briefs/`, then checks write access with a dry-run push. Forge
host keys are pinned (`StrictHostKeyChecking yes`). A leaked key only exposes its own repo.
Two projects with the same name cannot live in the same place: use `--group`.

### `spillway-env`: the environment and its workspaces

```bash
spillway-env name                 # name of this environment
spillway-env info [--json]        # name, domain, limit, workspaces in use, layout version
spillway-env setup [--check]      # agent-side setup, see phase 5 and "Run queue"

# one branch = one workspace
spillway-env workspace up <project-ref|repo-dir> <branch> [--base <ref>]   # prints the URL
spillway-env workspace ls [--json]
spillway-env workspace stats <slug>
spillway-env workspace down <slug>   # removes the workspace, route and worktree; keeps the branch
```

Exit codes: 1 failure, 2 usage (including the former `spillway-env up|down|ls|stats`, whose
message names the new command), 3 layout version.

`<project-ref>` is `<project>` or `<group>/<project>` (a bare name must resolve to exactly
one project); a repo dir also works but must be `<root>/[<group>/]<project>/repo`. Each
workspace gets a worktree in `<project-dir>/worktrees/<slug>` and the URL
`https://<slug>.dev.<your-domain>` (Tailnet only). `up` is idempotent: re-run it to rebuild.

**This Bash `spillway-env` applies none of the isolation refusals between workspaces.** A
container may mount `~/.ssh`, a Spillway folder or another workspace's volume, or take another
workspace's name on the shared network: nothing is refused or warned about. Only the Rust binary
[refuses these](../../docs/en/spillway-env.md#what-a-workspaces-containers-may-not-take). After
`up`, the Bash tool does run the rest of the audit (engine socket, privileges, capabilities,
limits, ports and namespaces: every criterion of the
[container engine spec](../../specs/spec-container-engine.md) but 10 and 11).

### `spillway-group`: groups of projects

```bash
spillway-group ls
spillway-group create <group>
spillway-group move <project-ref> <group>      # --dry-run, --allow-dirty
spillway-group move <project-ref> --root
```

A group is a folder directly under the root with a `.spillway-group` marker (one level only;
a group name must not be a project name at the root). `move` relocates the whole project
folder and relinks everything: git worktrees, workspace state files (project hook re-run for live
workspaces) and the Claude Code history. It refuses while a process has its working
directory inside the project or a worktree is dirty (unless `--allow-dirty`).

**Project contract.** The repo provides an executable hook `.spillway/workspace.sh up|down`,
run from the worktree. It receives `SPILLWAY_WORKSPACE_SLUG`, `SPILLWAY_WORKSPACE_NAME`
(`ws-<slug>`), `SPILLWAY_WORKSPACE_HOST`, `SPILLWAY_WORKSPACE_URL`, `SPILLWAY_ENV_NAME` (the
name of the environment, empty when not configured), `SPILLWAY_EDGE_NETWORK` and the
`SPILLWAY_CONTAINER_*` values below. All its
containers are named `ws-<slug>-...`; the web entry point joins the `edge` network with the
alias `ws-<slug>-web` and serves plain HTTP on port 80 (Traefik terminates TLS); databases stay on
a private network; `down` removes everything, volumes included. The hook is repo code run
as `spillway-agent`: only use `workspace up` on trusted repos.

**Security of the containers.** After the hook, `workspace up` inspects every container of the
workspace, one-off ones included, against section 9 of
[specs/spec-container-engine.md](../../specs/spec-container-engine.md). One violation stops the
workspace's containers, and the command fails with one line per problem:

```
[spillway-env] posture_violation: ws-dark-mode-db: no CPU limit (criterion 4)
```

**This Bash `spillway-env` does not isolate workspaces from each other's mounts and names.**
It is still the one on existing environments. The refusals of the Rust `spillway-env` (the name or
alias of another workspace; mounts of `~/.ssh`, `/run`, Spillway's folders or another
workspace's volume, read-only ones included) and its `shared_mount` warnings have not been
ported: here a container may take them
([what the Rust binary checks](../../docs/en/spillway-env.md#what-a-workspaces-containers-may-not-take)).

Spillway does not choose how the project creates its containers and does not change them: the
project declares the settings itself. On **each** container:

| Required | Value available to the hook | Compose | `podman run` |
| --- | --- | --- | --- |
| CPU limit | `SPILLWAY_CONTAINER_CPUS` | `cpus` | `--cpus` |
| Memory limit | `SPILLWAY_CONTAINER_MEMORY` | `mem_limit` (and `memswap_limit`, same value: no swap beyond it) | `--memory`, `--memory-swap` |
| PIDs limit | `SPILLWAY_CONTAINER_PIDS` | `pids_limit` | `--pids-limit` |
| No capability outside the allowlist | `SPILLWAY_CONTAINER_CAPABILITIES` (space-separated) | `cap_drop: [ALL]`, then `cap_add` with what the container needs | `--cap-drop=ALL`, `--cap-add` |
| No new privileges | | `security_opt: ["no-new-privileges:true"]` | `--security-opt=no-new-privileges` |
| No published port, device, engine socket, privileged mode, or network, PID, IPC or UTS namespace of the environment | | no `ports`, `devices`, `privileged`, `network_mode: host`... | |

The three limits are the environment's values (`SPILLWAY_WORKSPACE_CONTAINER_*`). A project whose containers
need others declares them in its definition, `.spillway/project.toml`; each one replaces the
environment's value, lower or higher, for this project's workspace containers only:

```toml
[workspace.limits]
cpus = 2          # 0.01 to 1024
memory = "1g"     # <n>m (8 to 999999) or <n>g (1 to 999)
pids = 512        # 1 to 4194304
```

A container without a limit is a violation. A container whose limit is above the value the hook
received is only a warning on stderr, and the workspace runs:

```
[spillway-env] WARNING: limit_exceeded: ws-dark-mode-db: CPU limit 2 is above the applicable limit 1 (criterion 4)
```

The definition is untrusted: `python3` (3.11 or later, for its TOML parser) reads it as data, before
the hook runs. A value that is invalid or out of bounds, or a file that cannot be read, gives a
warning and the environment's value.

Give the variables a default (`${SPILLWAY_CONTAINER_CPUS:-1}`) in files also used outside
Spillway. A read-only root filesystem is recommended, not checked. An image whose entry point
starts as root and changes user (most databases) typically needs `CHOWN`, `DAC_OVERRIDE`, `FOWNER`,
`SETGID` and `SETUID`; a server on port 80 needs `NET_BIND_SERVICE`.

### `spillway-git-identity`: who made this commit

```bash
eval "$(spillway-git-identity <provider/model@version>)"   # agents
eval "$(spillway-git-identity --human)"                    # operator only
```

Sets the author name to `<operator> via Spillway Agent (<model>)`. Git has no default name
and `user.useConfigOnly` is set, so a session that did not declare its identity cannot
commit. The e-mail is chosen per forge from the remote (`includeIf`). Use
`spillway-agent@<your-domain>`, a mail alias added as a verified secondary e-mail on GitHub and
GitLab, so commits are linked to your accounts without exposing your personal address.
Forge noreply addresses also work. On GitHub, mind the "Block command line pushes that expose
my email" setting.

### Run queue: install a runner

On a new machine, follow [phases 1 and 2](#phases-1-and-2-system-ssh-access-tailscale-root-on-the-vps)
with `SPILLWAY_ROLES=runner` exported, from the whole `scripts/vps-dev-setup` folder: the script
needs `runq/server/`. It then:

- creates the account of the runs, `spillway-runner` (`SPILLWAY_RUNNER_USER`): no password, no group in
  common with the others, no key that opens a shell;
- installs `runq` and `runq-gate` in `/usr/local/lib/spillway/runq/`, owned by root;
- creates the state in `/var/lib/spillway/runq/`. The agents' account can read the queue, the history
  and the logs (`spillway-env run list`), and change nothing;
- writes `env.sh` there, the `PATH` of the runs: the system folders, and `/opt/*/bin` when it holds
  `node` or `pnpm` and only root can change it. Run `bootstrap.sh` again after installing such a
  tool. To write your own `env.sh`, remove its first line: the script then leaves it alone;
- writes the keys of the clients.

Runs that start containers also need `podman-setup.sh`. Then [declare each
project](#run-queue-declare-a-project).

**Clients.** Each environment that sends runs has one file, `/etc/spillway/runner-clients/<name>.pub`,
owned by root, with its bare `ssh-ed25519` public key. `<name>` is the name of that environment, and is
shown as the source of its runs. An optional first line narrows the addresses it may come from; they
must be inside the tailnet:

```
# from: 100.64.0.10
ssh-ed25519 AAAA... runq spillway-agent@dev-server-1
```

After adding, changing or deleting a file, as root in the verified folder:

```bash
bash vps/bootstrap.sh keys
```

**If it ends with an error, nothing was revoked or added**: the keys installed before still give
access, and the last line says so. It uses the roles recorded in `environment.conf`, whatever
`SPILLWAY_ROLES` holds in your shell. After a revocation, check that the script ended without error.

It rewrites the key file of the runs' account and nothing else. The restrictions of each line are
written by the script; a file that already holds options is refused. So is a key found twice, or one
that also opens a shell. If the installed file holds a key that no source has, the script stops and
prints it: move it to a source file, or pass `SPILLWAY_DROP_UNKNOWN_KEYS=yes` to remove it.

### Keys of a remote orchestrator

On an environment with the role `dev`, `/etc/spillway/orchestrator-clients/<name>.pub` authorizes a
[remote orchestrator](../../docs/en/orchestrator.md#a-remote-orchestrator), for the projects of its first
line only. The rules of the files, and `bootstrap.sh keys`, are those of the run queue clients.

### Run queue: declare a project

The project says how its runs are prepared in its definition, `.spillway/project.toml`
([specs/spec-project-definition.md](../../specs/spec-project-definition.md#runs)):

```toml
[runs]
prepare = ["npm", "ci"]             # before each run, in the working directory
env = { TEST_MAX_WORKERS = "2" }    # variables of every run
env_template = ".env.test.example"  # copied to .env before each run
# project_name = "shop-site"        # its name on the runner, when it differs
```

No secret in it, and no address of a development database: a run executes the code of any branch.
A runner knows a project by this name alone. The same project on two environments shares its place
there, as intended. Two **different** projects with the same name need a `project_name`. Within one
environment, `workspace up` and `project run-settings` refuse such a name. Between two environments the
runner does: it keeps the repository of the first declaration (`github.com/jane/shop`, the same over SSH
and HTTPS, without a user or a token) and refuses the settings of any other, with a message that names
`runs.project_name`. The workspace starts with the warning, but its runs would still use the folder and
the settings of the other project: give it a `project_name` before running anything. A `project_name` is
also needed when the name has an upper-case letter or a dot.

This stops a mistake, not a malicious client: the key of the runs may declare any project and says itself
which repository it comes from.

**The repository moved** (renamed, or another forge). Its declarations are refused until the runner
forgets the former one. Change the `origin` of its clones first, then, as root on the runner:

```bash
/usr/local/lib/spillway/runq/runq forget <name on the runner>
```

The next `workspace up` gives the new one. The key of the runs cannot do this. The settings, the working
folder and the files written by hand stay.

**Declare it, or apply changed settings.** Nothing to do by hand: on an environment with a runner,
`spillway-env workspace up` creates the project on the runner and sends its settings, each time. They
are those of the default branch as the clone of that environment knows it, so a change counts once it is
merged and fetched, at the next `up`. They replace those declared before and apply from the next run
that starts.

A runner that does not answer, or refuses, is a warning (`runner_project_undeclared`): the workspace
starts, and the runner keeps the settings it has. To see them, or to send them again without a
workspace, as the agents' account on the dev environment:

```bash
spillway-env project run-settings <project> --json                        # read them
spillway-env project run-settings <project> | runq-remote declare <name on the runner>
```

Update the runner before its clients: a `runq-gate` from before this request refuses it, and a
`runq-remote` from before does not know it (run `runq-client-setup.sh` again after `spillway-update`).

**What the key of the runs may do here.** Create a project and replace its declared settings: 1 MiB at
most, received within a minute, checked before anything is written, never read by a shell. It cannot
remove a project, nor change the files below. A run already executes any command under the account
that owns these settings, so this adds almost nothing to what the key allows.

**Settings of this runner only.** Files written by hand in `/var/lib/spillway/runq/projects/<project>/`
are stronger than the declared ones, and a new declaration leaves them alone: `project.conf` (variables),
`dotenv` (the `.env`), `prepare` (a program).

**Start again from a clean folder.** The working directory is reused from one run to the next, with the
files Git ignores (dependencies, caches, `.env`). To remove them, as root:

```bash
/usr/local/lib/spillway/runq/runq clean <project>
```

It waits for its turn in the queue. Use it after removing `env_template`, or when a run fails for no
reason in its code.

**Projects share the runner.** One run at a time, all projects together, in the order they arrive.

### Run queue: link an environment to a runner

Heavy runs (hooks, tests, typecheck) go to a runner through `runq-remote`
([specs/spec-runq.md](../../specs/spec-runq.md)). Linking a dev environment takes one command on
its side, and one file added on the runner.

**Link.**

1. On the runner, read its host key: `cat /etc/ssh/ssh_host_ed25519_key.pub`. Take it from a
   session you trust, never from `ssh-keyscan`: this value is what protects the first connection.
2. On the dev environment, as the agent user, add three variables to `spillway-env setup`
   (phase 5), or run the script alone:

   ```bash
   SPILLWAY_RUNQ_RUNNER_HOST=<runner address> SPILLWAY_RUNQ_RUNNER_USER=spillway-runner \
   SPILLWAY_RUNQ_RUNNER_HOSTKEY="ssh-ed25519 AAAA..." bash /usr/local/lib/spillway/setup/runq-client-setup.sh
   ```

   It creates the key `~/.ssh/runq_ed25519` (once, never regenerated), pins the host key in
   `~/.ssh/known_hosts`, writes the SSH alias `runq-runner` (`~/.ssh/config.d/runq.conf`),
   installs `runq-remote` and `spillway-settings` in `~/.local/bin`, puts that folder on `PATH` in `~/.bashrc` when a
   non-interactive shell does not have it, and sets `SPILLWAY_RUNQ_HOST=runq-runner` in
   `~/.config/runq/config`. A second run changes nothing.
   If it reports `runq-remote` missing, the tooling was installed by an older `spillway-update`:
   run `spillway-update` once more with the same archive.
3. On the runner, put the printed public key in `/etc/spillway/runner-clients/<name>.pub` and run
   `bootstrap.sh keys` (see [Install a runner](#run-queue-install-a-runner)). Never add it to an
   `authorized_keys` file yourself: without its restrictions it would open a shell.
4. From the client, check the link. `SPILLWAY_RUNQ_PROJECT` is a project already declared on the runner
   (by a first `workspace up`); without it the push check is skipped, and without a runner all seven are:

   ```bash
   SPILLWAY_RUNQ_PROJECT=<project> verify/verify-access.sh
   ```

**Programs installed by hand.** On the operator's workstation, `runq/client/runq-remote` and `bin/spillway-settings.sh` (as
`spillway-settings`) go together in `~/.local/bin/`. On a runner installed by hand and not migrated yet
(migration 0006), `runq`, `runq-gate` and `spillway-settings` are in `~/runq/bin/`. Install the library first when updating. Without
it these programs stop with code 2.

**Rotate the key.** The script never replaces a key, so move the old one aside first. Runs of this
environment fail with code 69 between steps 1 and 2.

1. On the dev environment: `mv ~/.ssh/runq_ed25519 ~/.ssh/runq_ed25519.old`, delete
   `~/.ssh/runq_ed25519.pub`, then run the setup script again: it prints the new key.
2. On the runner: replace the key in `/etc/spillway/runner-clients/<name>.pub`, then
   `bootstrap.sh keys`.
3. Run `verify-access.sh`, then delete `~/.ssh/runq_ed25519.old`.

If the **runner's** host key changes (reinstalled runner), the script refuses to replace the pin.
Read the new key on the runner, run `ssh-keygen -R <runner address>` on the dev environment, then
run the script again with the new value.

**Revoke an environment.** On the runner, delete `/etc/spillway/runner-clients/<name>.pub` and run
`bootstrap.sh keys`: this alone cuts the access, for new connections. A run already started goes on:
stop it with `/usr/local/lib/spillway/runq/runq cancel <task>`, as root on the runner. Then, if the environment stays in use, delete `~/.ssh/runq_ed25519*`,
`~/.ssh/config.d/runq.conf` and `~/.config/runq/config` on it.

**Who can use the key.** The private key has no passphrase and is readable by any process of the
work account. This is intended: agents run the hooks, without a terminal. What limits a leak is the
restriction on the runner: the key can queue, list, read and cancel runs, nothing else. A run does
execute arbitrary code on the runner, under the account of the runs, which is why a runner holds no
secret: no forge token, no deploy key, no production `.env`.

### Claude Code config of the agent account

Agents launched by the operator must not stop on "Trust this repository" or on routine
permission prompts. As `spillway-agent`, `agent/claude-agent-setup.sh` (idempotent, needs
`python3`):

- merges into `~/.claude/settings.json` `permissions.defaultMode = "auto"` and an allowlist
  of local commands: `cargo` build/test/check/clippy/fmt/metadata/tree, `bats`,
  `shellcheck`, local Git (status, diff, log, show, add, commit, mv, rm, switch, checkout,
  branch, fetch, worktree list, rev-parse, ls-files, grep) and read-only Podman (ps,
  inspect, info, version, network ls/inspect, volume ls, images, logs). Existing keys and
  rules are kept, nothing is removed; the previous file is saved as
  `settings.json.bak-<UTC timestamp>` before any change; the write is atomic, mode 600;
- installs `claude-trust`, with `spillway-settings` next to it, in `~/.local/bin` (keep `~/.local/bin` on `PATH`,
  see above).

`claude-trust <absolute-dir>...` sets `projects[<realpath>].hasTrustDialogAccepted = true`
in `~/.claude.json`, keeping everything else (exclusive lock on `~/.claude.json.lock`,
atomic write, mode 600; exit 2 on a relative path, 1 on a missing directory).
`spillway-env workspace up` calls it on the worktree when it is installed. To trust another
folder before launching an agent there, run it by hand:

```bash
claude-trust <workspace-worktree>
```

Security notes:

- The agent account is non-root, Podman is rootless, the GitHub token on the environment is
  read-only, and no secret is stored in these settings. Pushes stay on the operator
  workstation, after review.
- The allowlist has no network-writing command: no `git push`, no `podman run`/`rm`, no
  package installs. `git fetch` only reads from the remote.
- Auto mode still asks for, or blocks, risky actions that are not on the allowlist. The
  script never sets `bypassPermissions`.
- Claude Code itself writes `~/.claude.json` without taking the lock: avoid running
  `claude-trust` while an agent is starting on the same account.

## Operator account

The human operator logs in as `spillway-operator` (`SPILLWAY_OPERATOR_USER`), by key, from the
tailnet. It is the only account that can become root (`/bin/su -`, root password). `spillway-agent`
stays the account of agents and of the Spillway client. Root SSH login stays disabled. With the Rust
`spillway-env`, it is also the only account that approves the commands of the projects
([how](../../docs/en/spillway-env.md#approval-of-project-commands)).

- Use a **separate SSH key with a passphrase** for it: agents may run on your workstation. Keep it
  out of any ssh-agent they can reach (`IdentityAgent none` in `ssh_config.snippet`). The server
  cannot check the passphrase.
- After moving an existing environment, **change the root password once** (`passwd root`, from the
  operator account): the current one was typed from the agents' account.
- Do not run anything of the agents' account from the operator session, and put no secret on a
  command line: every account sees the command lines of the others (`/proc` is not restricted).

**Tested, and not tested.** The migration was run from start to finish on disposable Debian 13
machines, a virtual machine included (real logins, reboot, power cut while it waits). The real
Tailscale and the Debian image of your provider were not part of it: **keep the provider console
open**, logged in as root, until a new login of the operator account becomes root.

**Existing environment.** Install the new tooling with `spillway-update` (the last time from
`spillway-agent`), then run `spillway-migrate apply`, preferably from the provider console: the root
password is then not typed in the agents' account again. The migration:

1. asks for the account name and the public key, creates the account and lets it in, without
   removing anything;
2. waits. In a second terminal: `ssh dev-server-1-operator`, `/bin/su -`, then the `confirm` command
   it printed, which only accepts a shell coming from a login of the new account;
3. then removes `su` from `spillway-agent` and installs the polkit rule.

Type `abort` to stop before step 3: both ways in are kept, and `apply` can be run again. To go back
afterwards, as root:

```bash
bash /usr/local/lib/spillway/migrations/0005-operator-account.sh revert
```

`su` is given back to the accounts that had it, the polkit rule is removed and the layout returns to
v4, so the layout commands refuse until you apply again or install the former tooling. The operator
account is kept. To remove it too: restore `/etc/spillway/10-spillway.conf.before-operator` to
`/etc/ssh/sshd_config.d/10-spillway.conf`, run `sshd -t && systemctl reload ssh`, then
`userdel --remove spillway-operator` and delete `/etc/ssh/authorized_keys/spillway-operator`.

## Security model

- **No inbound public port.** nftables (own table `inet spillway`, never `flush ruleset`, so
  Tailscale's rules survive) accepts SSH, and HTTPS unless `SPILLWAY_HTTPS_REDIRECT=no`, on
  `tailscale0` only, plus Tailscale's UDP
  port, ICMP and DHCPv6. Tailnet 443 is redirected to Traefik on 8443, so the unprivileged
  port range is not lowered.
- **Two SSH users**: `spillway-agent` for agents and the Spillway client, `spillway-operator` for
  the human operator. Key-only, keys accepted from Tailscale addresses only, authorized keys owned
  by root (the operator's readable by the operator only), no sudo, no privileged group, no group in
  common, homes in mode 700. The operator account has no forwarding.
- **A third one on a runner**: `spillway-runner` executes the runs, so that they cannot change the
  files of the agents, nor an agent those of the runs. Its keys only reach `runq-gate`; sshd refuses it
  a terminal and any forwarding. The gate, `env.sh` and the key files belong to root: a run cannot
  change what filters the next connection. Runs share this account: a run can reach the working
  directory and the settings of another project of the same runner.
- **Root** only from `spillway-operator`, with `/bin/su -` and a unique root password: `su` is
  restricted to the `su-users` group (pam_wheel), and polkit (`run0`, `systemctl`) asks for an
  account without password, so the root password is useless to other accounts. Root SSH login is
  disabled. `kernel.yama.ptrace_scope = 1` stops a process from attaching to another one it did not
  start. Root scripts force a system `PATH`.
- **SSH forwarding**: local only, and only to the VPS itself (`PermitOpen` localhost), as
  needed by VS Code Remote-SSH and OpenCode Desktop. No remote forwarding, sockets, tunnels,
  agent or X11 forwarding: the VPS cannot reach back to the client or relay to other hosts.
- **Containers** are rootless (root in a container is an unprivileged subordinate UID).
  Workspace containers never publish ports on the machine. `workspace up` checks their limits,
  capabilities and isolation, and stops the workspace on a violation (see "Project contract").
  It is a check at start, not a sandbox: the hook itself runs as `spillway-agent`.
- **Traefik**: file routes, no Podman socket, no dashboard, read-only container with all
  capabilities dropped, image pinned by digest, `X-Robots-Tag: noindex`.
- **Secrets**: OVH keys are Podman secrets of the agent; deploy keys and the run queue key have no
  passphrase. Any process of `spillway-agent` can read them all: keep the OVH key scoped to one zone and only
  grant write access to the repos that need it.
- **What the agents' account keeps**: it sees the other accounts' command lines and can use
  network services on the machine. It can tamper with its own start-up files, so never become root
  from a session opened in it. (Planned: one container per agent with only its worktree mounted.)

## Limits and settings

- `/etc/spillway/environment.conf` (root-owned: agents can read it, not change it; one
  `KEY=value` per line, no quotes, no secret):
  - `SPILLWAY_ENV_NAME`, `SPILLWAY_DEV_DOMAIN`, `SPILLWAY_OPERATOR`: see [Site values](#site-values);
  - `SPILLWAY_OPERATOR_USER`, the [operator account](#operator-account) (default `spillway-operator`);
  - `SPILLWAY_ROLES`, `SPILLWAY_HTTPS_REDIRECT` and the `SPILLWAY_TS_TAG_<ROLE>` that were given: see
    [Roles and network tags](#roles-and-network-tags);
  - `SPILLWAY_RUNNER_USER` and `SPILLWAY_RUNQ_HOME`, on a runner: the account of the runs and the folder
    of the queue. Written by `bootstrap.sh`, which refuses to change them afterwards;
  - `SPILLWAY_MAX_WORKSPACES`, the number of simultaneous workspaces (default 4);
  - `SPILLWAY_WORKSPACE_CONTAINER_CPUS` (default 1), `SPILLWAY_WORKSPACE_CONTAINER_MEMORY` (`512m`; `k`, `m` or
    `g`) and `SPILLWAY_WORKSPACE_CONTAINER_PIDS` (256): the limits handed to the project hooks for each
    container, unless the project declares its own (see "Security of the containers" above). A
    missing, malformed or zero value gives the default;
  - `SPILLWAY_ROOT`, the projects root (default `~/spillway`; the environment variable
    `SPILLWAY_ROOT` wins over the file, used by `verify-workspaces.sh`). It must be an absolute
    path without `..`. It replaces the old `~/repos` / `~/worktrees` layout (layout v2,
    migration `0002-project-folders.sh`).
  - `SPILLWAY_EDGE_NETWORK`, the Podman network shared with Traefik (default `edge`; read by
    the migrations, which run with a clean environment);
  - `SPILLWAY_MAX_WORKSPACES_CEILING` (4), `SPILLWAY_AUTO_UPDATE` (`patch`), `SPILLWAY_MAX_RUNS` (1) and
    `SPILLWAY_MAX_RUNS_CEILING` (4): written with these defaults for the future Rust `spillway-env`;
    the Bash tooling ignores them.

  `/etc/spillway` is `755 root:root` and `environment.conf` `644 root:root`; the root password
  marker in the same folder stays `600`. `bootstrap.sh` sets these modes on every run but
  creates the file only when it is missing: a re-run keeps its content, apart from the settings of the roles. When the file exists
  but cannot be read, `spillway-env` warns on stderr and uses the default limit.
  `verify-access.sh` checks all this.
- Traefik is capped at 256 MiB RAM, 1 CPU, 256 PIDs.
- Swap (default 4 GiB, `vm.swappiness = 10`) is a safety net against OOM during builds, not
  extra working memory.

## Development

See [CLAUDE.md](CLAUDE.md) for conventions. From the repo root:

```bash
shellcheck -S warning scripts/vps-dev-setup/*/*.sh
bats scripts/vps-dev-setup/tests/
```

The `runq/` scripts have no `.sh` suffix; from this folder: `shellcheck -S warning runq/*/* tests/runq-fake-ssh`.
