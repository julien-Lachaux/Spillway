# `spillway-env` (Rust): command line and RPC

[Français](../fr/spillway-env.md)

One binary per environment, run under the agent account, never as root (except `setup`,
`install` and `self-update` on a remote environment). It never asks a question. Results go to stdout, messages to stderr.

Implemented today: `version`, `environment info|check|stats|history`,
[`metrics collect|install`](#cpu-and-memory-history),
[`journal export`](#attempt-journal), [`run list|output`](#runs-of-a-runner), the
[`repo`](#repositories-and-deploy-keys), [`group`](#groups-and-shared-context) and [`identity`](#git-identity) commands,
`workspace list|show|up|down|stats|logs`, `worktree list|remove`, `route list|remove`,
[`trust list|add|remove`](#trusted-repositories),
[`project approve`](#approval-of-project-commands), and
`environment request-limit|request-update|request-roles|request-runner`
([requests](#requests-and-the-update-service)),
[`install`](install.md) and `self-update`.
On a [local environment](#local-environment): `setup`, and the requests are applied at once.
On a remote one, root runs [`setup`](#settings).
The other commands of the contract answer `unknown_command`. The Bash tool of
[scripts/vps-dev-setup/](../../scripts/vps-dev-setup/README.md) stays the reference until this
binary is delivered. Calls that change something are recorded in the
[call journal](#call-journal).

## Command line

```bash
spillway-env version
spillway-env environment info [--json] [--actor <actor>]
```

The output is plain text; `--json` prints the result line described below. `<actor>` is
`operator`, `orchestrator` or `provider/model@version`; without the option it is
`$SPILLWAY_MODEL`, else `unknown`. It is declared, not verified: on a remote environment,
[`project approve`](#approval-of-project-commands) and [`trust add|remove`](#trusted-repositories)
look at the account instead.

## Local environment

A workstation is an environment like a server: same commands, workspaces and layout, all under
the operator's account, without root. Its settings are
`~/.config/spillway/environment.conf`, and its URLs are `http://<slug>.localhost:<port>`: use
the `url` a command returns, never build one.

It needs Git, `curl`, rootless Podman 5.1 or later and a systemd user
session (on WSL, `systemd=true` in
`/etc/wsl.conf`). Then:

```bash
spillway-env setup --operator "Jane Doe"     # [--name] [--port] [--image] [--runner]
spillway-env environment check
spillway-env repo prepare https://github.com/acme/demo-site   # then add the key, and repo clone
spillway-env project approve demo-site --actor operator       # if it declares commands: read
spillway-env project approve demo-site --actor operator --fingerprint <shown>    # then approve
spillway-env workspace up demo-site fix/login
```

`setup` can be run again; it keeps what it is not asked to change. It

- writes the missing settings: name `local`, roles `sensei,dev`, and the runner given with
  `--runner <name>` (a runner or roles already set are kept, with a warning for a runner);
- creates the edge network and pulls the Traefik image if it is absent;
- writes `~/.config/spillway/traefik/traefik.yml` and the user unit
  `~/.config/containers/systemd/traefik.container` (`traefik.service`, container
  `spillway-proxy`, pinned to the image that was pulled);
- starts it and waits for it to answer on `127.0.0.1:<port>`; with SELinux, starting it relabels
  `~/.config/spillway/traefik` so that containers can read it;
- installs and starts the [metrics collector](#cpu-and-memory-history).

The proxy listens on the loopback address only, over plain HTTP, has no API and no access to
Podman. The port is `SPILLWAY_PROXY_PORT`, 8880 by default, since a rootless proxy cannot take
80; run `setup --port <port>` to change it, then `workspace up` on existing workspaces to renew
their URLs. Run without root; it refuses (`not_permitted`) as root, or when a
`traefik.service`, a unit (the collector's included) or a proxy configuration that it did not
write is there.

The unit starts with the user session; `loginctl enable-linger` starts it at boot. To update
Traefik, run `setup --image docker.io/library/traefik:<version>`. To remove the proxy:

```bash
systemctl --user stop traefik.service
rm ~/.config/containers/systemd/traefik.container
systemctl --user daemon-reload
```

Browsers resolve `*.localhost` to the machine itself. Some other programs do not: for those,
`curl --resolve <host>:<port>:127.0.0.1 <url>`.

`spillway-env environment request-limit --max-workspaces <n>` (or `--max-runs <n>`, `runner`
role) writes the limit into the settings file, keeping its other lines. It refuses fewer
workspaces than exist, and more runs than `SPILLWAY_MAX_RUNS_CEILING`. RPC arguments:
`max_workspaces` or `max_runs`, one of them; the answer is `{"limits":{...}}`, as in
`environment info`. On a remote environment it is a [request](#requests-and-the-update-service).

The other requests are applied at once too, under the same refusal rules as on a remote
environment; the answer is `{"request":{"kind","value","state":"done"}}`.

- `request-roles <role,...>` writes `SPILLWAY_ROLES`; a declared `sensei` stays. Adding
  `orchestrator` first downloads `spillway-orchestrator`, at the installed version, to
  `~/.local/bin`; removing it deletes that file if Spillway installed it.
- `request-runner <name>|--none` writes or removes `SPILLWAY_RUNNER`.
- `request-update <version>` replaces, in `~/.local/bin`, the binaries recorded by
  [`install`](install.md), and only those. A file changed since is never replaced. While an
  agent or a workspace command runs, it answers `busy`: ask again later. `environment info`
  gives the last one as `update`. There is no daily automatic update on a local environment.

Downloads made by `request-update` and `request-roles` must be signed, as for the
[update service](#the-service): without `/etc/spillway/release.pub`, which only root writes,
they answer `not_configured`.

## Repositories and deploy keys

One deploy key per repository and environment, with **write** access, added on the forge by
hand. `spillway-env` calls no forge API and holds no token. github.com and gitlab.com (with
subgroups).

```bash
spillway-env repo prepare https://github.com/acme/demo-site   # prints the public key and the page
spillway-env repo clone https://github.com/acme/demo-site     # once the key is added
spillway-env repo list
spillway-env repo check demo-site            # what the forge accepts now
spillway-env repo move demo-site shop        # into the group "shop"; --root to move it back
spillway-env repo remove shop/demo-site      # the answer names the key to delete on the forge
```

`prepare --rotate` replaces a revoked key. A project is `<project>` or `<group>/<project>`
([layout](../../specs/spec-spillway-layout.md)); a bare name must be unique. A project with
workspaces is neither moved nor removed. `remove` also refuses uncommitted changes, commits
missing from the remote and stashes, unless `--force`; documents in `briefs/` stay.

The keys (`~/.ssh/repos/`), aliases (`~/.ssh/config.d/`) and pinned forge host keys are those
of `repo-add`. Commands that change something are refused while a migration runs or when the
machine is not at the expected layout version.

RPC arguments: `url`, `rotate`, `project`, `force`, `group` (`null` for the root).

## Groups and shared context

A group holds the projects of one product, with a description and, optionally, a shared context: a
repository cloned in `<group>/context/` that its workspaces may mount read-only
([spec](../../specs/spec-groups.md)).

```bash
spillway-env group set shop --description "Site and API" --context https://github.com/acme/shop-context
spillway-env repo prepare https://github.com/acme/shop-context   # then add the key, without write access
spillway-env group sync shop --context https://github.com/acme/shop-context   # clones it; again later, to update it
spillway-env group list
spillway-env group set shop --description "Site and API" --no-context
```

`set` creates the group or replaces both values. Changing or removing the context deletes its clone
and its key, when nothing else uses that key; the answer names the key to delete on the forge. It is
refused while the group has workspaces (`repo_in_use`), or when the clone holds work missing from
the remote (`worktree_dirty`). `sync` refuses such a clone too, and never runs on its own.

The description and the context are kept in `<group>/.spillway-group`, which agents can write. So
`sync` takes the repository you expect, and refuses when the file names another one
(`invalid_request`); `updated_at` is information, not proof.

Whoever can write to the context repository influences every project of the group: review its
changes, and keep its deploy key read-only.

RPC arguments: `name`, `description`, `context` (a URL, or `null`).

## Git identity

```bash
spillway-env identity setup --github-email <address> --gitlab-email <address>
spillway-env identity status
eval "$(spillway-env identity export mistral/devstral-2@25.12)"   # or --human (operator)
```

`setup` makes Git refuse a commit without a declared name (`user.useConfigOnly`) and take the
e-mail address from the forge of the remote. Addresses are never printed back. The operator's
name is `SPILLWAY_OPERATOR` in the settings file. The commits that `spillway` and the application make
on the workstation (adoption, change of the definition) keep the name Git has; when it has none, they
take the operator's, as `--human` gives it.

RPC arguments: `model` or `human` (`identity.show`), `emails.github` and `emails.gitlab`
(`identity.setup`). `identity export` exists on the command line only.

## Workspaces

```bash
spillway-env workspace up <project> <branch> [--base <ref>]
spillway-env workspace down <slug> [--force]
spillway-env workspace list [--project <project>]
spillway-env workspace show|stats <slug>
spillway-env workspace logs <slug> [--container <name>] [--tail <n>]
spillway-env worktree list [--project <project>]
spillway-env worktree remove <path> [--force]
spillway-env route list [--probe]
spillway-env route remove <host or URL>
```

`<project>` is `<project>`, `<group>/<project>` or the path of the clone. In a request the
arguments have the same names (`repo`, `branch`, `base`, `slug`, `force`, `project`,
`container`, `tail`, `path`, `probe`, `address`).

`up` creates the worktree, runs the project's `workspace.up` command of
`.spillway/project.toml` (an argv list, run from the worktree without a shell), audits the
containers, writes the route and waits for the URL. Calling it again runs the command again,
without stopping anything first: the command must replace what already runs, for example with
`podman compose up --detach --build --force-recreate`, or the application may keep its old code.
The command receives `SPILLWAY_WORKSPACE_SLUG|NAME|HOST|URL`, `SPILLWAY_ENV_NAME`,
`SPILLWAY_EDGE_NETWORK`, `SPILLWAY_RUNNER` (empty without a runner) and
`SPILLWAY_CONTAINER_CPUS|MEMORY|PIDS|CAPABILITIES`, in a group whose
[shared context](#groups-and-shared-context) is cloned `SPILLWAY_GROUP_CONTEXT` (its folder, to
mount read-only: `--volume "$SPILLWAY_GROUP_CONTEXT:/context:ro"`), plus a
minimal environment (`HOME`, `PATH` of the system, the user session): nothing else of the
caller's. Its time limit is the project's `timeout_seconds`, else
`SPILLWAY_HOOK_TIMEOUT_SECONDS` (300), and never more than
`SPILLWAY_HOOK_TIMEOUT_MAX_SECONDS` (1800). Without a `workspace.up`, the workspace is a
worktree only and has no URL.

The workspace object of `up`, `show` and `list` says where a start is in its `step` field:
`worktree`, `containers` (the project's command or declared containers, then their audit) or `route`
(the route and the wait for the URL). It is set while the state is `starting`, keeps the step a start
stopped at once it is `failed`, and is `null` otherwise. A project with neither `workspace.up` nor
`workspace.containers` has the `worktree` step only. An older `spillway-env` does not send the field, and a client ignores a
step it does not know.

On an environment with a runner (`SPILLWAY_RUNNER`), `up` also prepares the project's runs. A failure
there is a warning, and the workspace starts:

- It gives `runq-remote` the name of the project on the runner: `git config runq.project` in the clone,
  which every worktree shares. It is `runs.project_name` of the definition at the default branch, else
  the name of the project. A name already set by hand is only replaced by a declared one. A name the
  run queue does not accept, or that another project of the environment has too, gives the warning
  `runner_project_unnamed`.
- It creates the project on the runner and sends the settings of its runs, those `project run-settings`
  shows ([declare a project](../../scripts/vps-dev-setup/README.md#run-queue-declare-a-project)). When
  they do not get there within 20 s, the warning is `runner_project_undeclared` and the runner keeps
  those it has. It is the same when the runner keeps this name for another repository: declare
  `runs.project_name`.

A project whose hooks choose between a local run and the runner reads `SPILLWAY_RUNNER` in its `up`
command and writes what its own tools need, for example a line in its `.env`. Spillway writes no file
of the project, except its block of the [environment file](#environment-file-of-a-workspace) that the
project declares.

A worktree whose `.spillway/lock.toml` pins a newer Spillway than this `spillway-env` is refused
(`project_requires_newer`) by `up`, `agent start`, `workspace.tests-start` and
`workspace.changes`: update `spillway-env`. `down` and the other commands that read or clean up
keep working.

`up` and `down` run a command only once the operator has
[approved it](#approval-of-project-commands), with the scripts it runs.

The operator account (`SPILLWAY_OPERATOR_USER`, default `spillway-operator`) runs no agent and no
project command: under it, `up`, `down`, `agent start` and `workspace tests-start` answer
`not_permitted`.

### Environment file of a workspace

People and agents run tools in the worktree: a test database, a development server. Two workspaces of
one project would give them the same name and the same port. The project declares the file its tools
read, and `up` fills it in for each workspace:

```toml
[workspace.env_file]
path = ".env"                     # ignored by Git

[workspace.env_file.variables]    # the names your tools read
TEST_STACK = "{name}_test"
TEST_DB_PORT = "{port:test-db}"
TEST_DB_URL = "postgres://localhost:{port:test-db}/test"
```

| In a value | Becomes |
| --- | --- |
| `{slug}` | the slug |
| `{name}` | `ws-<slug>`, the start of the names of the workspace's containers, volumes and networks: `up` checks them and `down` removes them |
| `{host}`, `{url}` | the address of the workspace, empty without an application |
| `{port:<label>}` | a free port between 20000 and 29999; the same label gives the same port |

- The file is written at each `up`, before the project's command, and also for a workspace that is a
  worktree only. Spillway replaces its own block, between two comment lines, and keeps the rest. A
  variable set again after the block wins in most tools.
- A workspace keeps its ports until `down`; no other workspace of the environment gets them. Spillway
  does not reserve them against other programs: it only checks that nothing listens there when it
  chooses them. At most 20 labels.
- **A container of the workspace may publish these ports, on `127.0.0.1` only**, for example
  `127.0.0.1:${TEST_DB_PORT}:5432` in a compose file. Any other port is refused at the next `up`
  (`posture_violation`), which stops the workspace: a port without an address, on another address, chosen
  by the engine, or reserved by another workspace.
- **Name what you start after `{name}`**, as `TEST_STACK` above: it follows the rules of the workspace's
  containers (limits, capabilities, mounts), and `down` removes it with its volumes and networks. With
  another name, `up` does not check it and `down` leaves it on the environment.
- **Put a `_` after `{name}`, not a `-`.** With `{name}-test`, a branch `feat` and a branch `feat-test`
  would claim the same names: the container of the first would be judged and removed with the second. No
  slug holds a `_`.
- **A published port is open to every program of the environment**, the agents of the other workspaces
  included. Give a test database a password, and no real data.
- Git must ignore the file, and its folder must exist in the repository. A link is refused.
- Do not name the file in `up`, `down` or `reads`: their approval covers the content of the files, and
  this one differs in each workspace. The variables are not given to these commands as environment
  variables either; a tool that reads the file finds them.
- **No secret there**: the definition is committed.

`up` fails with `not_configured` when one of these rules is not met. A `spillway-env` that predates
`workspace.env_file` refuses the definition: update the environments first.

### What a workspace's containers may not take

**Only the Rust binary does this.** The Bash `spillway-env` of
[scripts/vps-dev-setup/](../../scripts/vps-dev-setup/README.md), still used on existing
environments, applies none of these rules: nothing is refused or warned about there, and they
have not been ported to it.

After the command, `up` checks every container of the workspace against section 9 of
[the container engine spec](../../specs/spec-container-engine.md). No container may publish a port, except
[those reserved for the workspace](#environment-file-of-a-workspace), on `127.0.0.1`. Two rules are about its
neighbours. A violation fails the workspace (`posture_violation`), stops its containers and
removes its route; the message names the container and the reason.

**Restart policy.** Restart policies are not allowed in a workspace: no container may have one
(`always`, `unless-stopped`, `on-failure`). **A project whose compose file uses `restart:` has
to remove it** (or set it to `"no"`) before its next `up`, which otherwise fails. The policy of
a refused container is removed before it is stopped, so a later `up` that only starts the same
container again passes; a container created anew from an unchanged compose file is refused
again. If the policy cannot be removed, the message says so, and you remove the container
yourself.

**Names.** A container may not have, on any network, the name or alias of another workspace
(`ws-<other>…`). `up` also looks at every running container of the shared network: one that
takes a name of this workspace without belonging to it, or that belongs to no workspace and
takes a name of another one, is stopped too.

**Writing outside the workspace.** A container may write only to the workspace's own worktree and
to volumes of the workspace: those named after it (`ws-<slug>_…`), labelled for it, or anonymous
ones that its containers made. Any other writable mount is refused, whatever it is: a folder of
the environment, the `.git` folder of the clone, a cache volume shared by several workspaces.
Mount it read-only, or give each workspace its own.

**Mounts.** No container may mount, read-only or not:

- `~/.ssh`;
- anything under `/run` or `/var/run`;
- a Spillway folder: `~/spillway` (or `SPILLWAY_ROOT`), `~/.config/spillway`,
  `~/.local/state/spillway`, `~/.cache/spillway`, `/etc/spillway`, `/var/lib/spillway`,
  `/var/cache/spillway`, `/var/log/spillway`, `/usr/local/lib/spillway`;
- a folder that holds one of these (the home folder, `/`), or a link that leads to one;
- the engine's storage, or the volume of another workspace: one named or labelled for it, or
  an anonymous one that its containers mounted first. If a refused workspace's container is left
  over and still holds such a volume, the message names it: remove it.

The exceptions are the workspace's own worktree and, for a project of a group, the group's
`context/` folder, read-only.

A folder that a volume's options name (`device`, `lowerdir`, `upperdir`, `workdir`) is judged as
a mount. A volume option Spillway does not know only prints a `shared_mount` warning.

**Shared read-only, with a warning only.** These two do not fail the workspace when they are
mounted **read-only**: `up` prints a `shared_mount` warning and goes on.

- The `.git` folder of the project's own clone (`<root>/<project>/repo/.git`), although it is
  inside a Spillway folder. It shows every branch of the project.
- A volume that no name or label gives to a workspace, also mounted by another one (a package
  cache that you fill yourself, for example).

**A project that uses a refused mount or name must adapt** before its next `up`: copy what it
needs into the worktree instead of mounting it from the home folder, and keep its Compose
volumes prefixed with the workspace's name (the default when the Compose project is
`SPILLWAY_WORKSPACE_NAME`). A volume shared on purpose needs a name that does not start with
`ws-`, and is mounted read-only.

`up` and `down` print progress before the result: event lines with `--json` or `rpc`, else
messages on stderr. They go on when the caller stops reading; `workspace show` gives the
outcome. `down` refuses a worktree with uncommitted or untracked files unless `--force`, and
keeps the branch. Exit status and error codes are those of the contract.

On the command line, `up` and `down` run from the target workspace's worktree, from the main
clone of its project, or from a folder outside every clone and worktree (subfolders count,
links are resolved). From another project or another workspace they are refused with
`session_mismatch` before anything changes; `details.session` and `details.target` give both
sides. `rpc` calls are not checked. This catches an agent's mistake, not a hostile agent,
which can change folder. Refusals are recorded in the
[call journal](#call-journal).

Like the `repo` commands that change something, `up`, `down`, `worktree remove` and
`route remove` are refused while a migration runs or when the machine is not at the expected
layout version. While `up` creates a worktree, the `repo` commands that change something answer `busy`.

`down` removes only what is the workspace's. A container that bears its name (`ws-<slug>…`)
but is labelled as shared infrastructure or for another workspace is left in place, and can make
a later `up` fail: `down` names it in a `container_kept` warning, and a failed `up` names it in
its message and in `details.containers_kept`. Remove it with the container engine if it is left
over.

State is in `~/.local/state/spillway/`. Workspaces made by the Bash tool are not listed or
taken over, but they count toward the limit and nothing of theirs is touched: remove them with
the Bash tool.

## Agents

```bash
spillway-env agent start <slug> --role <role> --provider <name> --model <model> \
    --brief-file <path> --attempt <n> --timeout-seconds <n> [--top-level] --actor operator
spillway-env agent show|stop <slug>
spillway-env agent logs <slug> [--tail <n>]
spillway-env workspace changes <slug> --base <ref>
spillway-env provider check [--test] [--provider <name>]
spillway-env provider show
spillway-env provider set <name> --from <file|-> [--dry-run] --actor operator
spillway-env provider set-key <name> --actor operator     # the key on standard input
spillway-env provider remove <name> --actor operator
```

Over RPC, `agent.start` takes `slug`, `role`, `provider`, `model`, `brief` (64 KiB at most),
`attempt`, `timeout_seconds` (86400 at most) and `top_level` (optional). It takes no argv and no environment variable.
`agent.start` and `agent.stop` are refused to an actor other than `operator` or `orchestrator`.

**Isolation.** Agents run directly on the environment, under the shared agent account
(`agents.isolation = "standard"`, the default), or each in a [sandbox](#agents-in-a-sandbox)
(`"sandbox"`) or a [container of its own](#agents-in-containers) (`"container"`). The definition is read at the default base branch (as last
fetched) and in the workspace's worktree: either one is enough to ask for isolation, and the base branch's mode wins. When one of them
cannot be read, `agent start` answers `not_configured`; it never falls back to the environment. The
`isolation` check of `environment check` fails while `standard` projects are beside isolated ones: an
agent of the shared account can reach every worktree.

**When isolation is required.** `agent start` answers `not_permitted` for a `standard` agent:

- of a repository the operator does not trust. **None is trusted by default**: declare those you
  trust with [`trust add`](#trusted-repositories). The origin of the clone tells which repository it is;
- of a task at the highest level of the matrix (`--top-level`, which the orchestrator passes), when the
  environment is shared: a workstation, several projects, or roles other than `dev` alone. Declare
  `SPILLWAY_ROLES=dev` on an environment that serves one project.

To go on, put the project in a sandbox or a container ([`spillway project mode`](projects.md#agent-mode))
and merge the pull request, or trust the repository if only its trust is missing. `repo list --json` gives
the rule per project (`isolation_required`: `never`, `top_level`, `always`). The `isolation` check fails
while an untrusted project is `standard`, and names the trusted repositories that are not on the
environment. The `settings` check fails on a misspelt `SPILLWAY_` name.

**Providers** are configured by the operator in `providers.toml`, beside the settings file
(`/etc/spillway/providers.toml`, root's, on a remote environment; `~/.config/spillway/` on a
local one):

```toml
[providers.example]
command = ["/usr/local/bin/example-agent", "{model}", "{role}", "{instructions}"]
test = ["/usr/local/bin/example-agent", "--version"]   # optional
quota = "40 requests a minute"                             # optional
note = "Prompts are recorded"                              # optional

[providers.example.models]                                 # optional
"example/large@2026-01-01" = "large-1"
```

`models` gives, by identifier of the matrix, the name the tool knows the model by: `{model}` becomes that
name. A model that is not there is passed as the matrix writes it. `SPILLWAY_MODEL` stays the identifier of
the matrix.

`quota` and `note` are words of the operator about the provider: the desktop app shows them as
written, and nothing reads them. Each is one line of 200 characters at most, and never a secret. A
`spillway-env` that does not know these keys, or `models`, refuses a file that has them: update it first.

The program is an absolute path or a name of `/usr/local/bin`, `/usr/bin` or `/bin`; there is no
shell. A whole argument `{model}`, `{role}` or `{instructions}` is replaced. The program gets:

- **its instructions**: `.spillway/agent-instructions.md`, the definition of the agent
  (`.spillway/agents/<key>.md`), then the overlay of the project. `{instructions}` becomes the path of
  a file that holds them, for a program that takes one (its system prompt, for example). Without that
  argument, they come before the brief on the standard input;
- the brief on its standard input, the workspace's worktree as current folder;
- a cleared environment with `HOME`, `PATH`, `SPILLWAY_MODEL`, `SPILLWAY_AGENT_ROLE`,
  `SPILLWAY_AGENT_ATTEMPT`, `SPILLWAY_AGENT_REPORT`, `SPILLWAY_AGENT_SESSION`,
  `SPILLWAY_WORKSPACE_SLUG` and the Git identity of the model. Provider keys are the program's
  own business: Spillway passes none.

The instructions are read on the default base branch: what a branch changes in them reaches no agent before its
merge, not even the one that reviews it. The tools a definition lists are not enforced: only the provider's
program and the isolation can do that. `agent start` answers `not_configured` when the overlay that the
definition of the project declares is not there or cannot be read; a project without the definition of the
agent gets a line in the log of the session. A `spillway-env` older than this argument passes
`{instructions}` as it is: update it first.

**The session** is detached: it goes on when the caller or its connection is gone. One per
workspace (`busy`), and `workspace down` is refused with `busy` while it lives, forced or not: the
message says to `agent stop` it first. `agent start` and `agent stop` are for the actors `operator`
and `orchestrator`; the actor is declared, not verified.
Its time limit kills it. `agent stop` ends every process of the session.

**Its result** (`agent show`): `state` (`running`, `exited`), `outcome`, `exit_code`,
`started_at` (`null`: no session ever), `finished_at`, `attempt`, `role`, `provider`, `model`.
The outcome follows the exit status: 0 `done`, 3 `gave-up`, 4 `quota`, anything else, a signal
or the time limit `error`. `tokens_in` and `tokens_out` are `null` unless the program writes
`{"tokens_in":1,"tokens_out":2}` to the file named by `SPILLWAY_AGENT_REPORT`. The session
runs under the same account as its report and log: both are what it says, not proof.

`agent logs` gives the last lines of standard output and error (200 by default, 5000 at most;
the last 2 to 4 MiB are kept), as they are: **untrusted**.

`workspace changes` gives the head `commit` and its `subject`, whether the worktree is `clean`, how many
`dirty_files` hold work that no commit has, how many `commits`
`base` does not have (`origin/<base>` when the clone has it), and the `files` committed since the
branch left it, with `added` and `removed` lines (`null` for a binary file). It fetches nothing.

`provider check` gives per provider `configured` (its program is there) and `responds` (`null`
unless `--test`, which runs its `test` command; with `--provider`, only that provider's; the tests
run side by side, and one that takes more than 40 seconds does not respond), with its
`quota` and `note` when the file has them.

`provider show` describes them, with the domain names of `egress.toml`. No key is ever shown: only whether
the agent account can read its file. Over RPC, `look_for` is a list of programs to find, which are not run.

**Changing them.** On a local environment, `provider set` writes one provider and leaves the other lines and
the comments of the file as they are. It reads one JSON object, from a file or from standard input:

```bash
spillway-env provider set example --from - --actor operator <<'JSON'
{"command": ["~/bin/example-agent", "--model", "{model}"],
 "test": ["~/bin/example-agent", "status"],
 "models": {"example/large@2026-01-01": "large-1"},
 "container": {"program": "~/bin/example-agent", "command": ["/agent", "--model", "{model}"],
               "key": "EXAMPLE_API_KEY", "key_file": "~/.config/spillway/keys/example"},
 "domains": ["api.example.com"]}
JSON
```

- `--dry-run` checks everything and gives the exact lines, without writing them.
- `domains` are added to `egress.toml`. None is ever removed: another provider may need it.
- A value that looks like a key is refused. A key goes through `provider set-key`, which reads it on standard
  input and writes it to `~/.config/spillway/keys/<name>`, readable by the account alone. It is in no
  argument, no journal and no repository.
- `provider remove` also deletes that key file, and leaves any other one.

On a remote environment a provider is a command the agents run, so the file is root's: these commands answer
`not_permitted`, except `set --dry-run`, which gives root what to write. The desktop app
([Configuration › Model providers](guide/tasks.md#model-providers)) shows the steps.

### Trusted repositories

The agents of a trusted repository may run in the `standard` mode, without isolation: they then reach
whatever the agent account reaches on this environment, the other repositories and their deploy keys
included.

```bash
ssh dev spillway-env trust list                                          # any account
ssh dev-operator spillway-env trust add github.com/acme/demo-site        # the operator account
ssh dev-operator spillway-env trust remove github.com/acme/demo-site
```

A repository is written `github.com/owner/repo`, one at a time, without wildcard; case is ignored. It
may be trusted before it is cloned, and stays trusted after `repo remove`: remove its trust too.
Removing the trust stops no session under way.

**On a remote environment, the list belongs to the operator account**, as the
[approvals](#approval-of-project-commands) do: `/var/lib/spillway/operator/trusted-repos.json`, read
under the same conditions. `trust add` and `trust remove` answer `not_permitted` to any other account,
whatever `--actor` says. A list that cannot be read, or that another account could have written, trusts
nothing, and the `isolation` check says why.

Until the operator account changes the list for the first time, `SPILLWAY_TRUSTED_REPOS` in root's
settings is the list: `github.com/owner/repo`, comma-separated. That first change keeps the
repositories of the setting; if its value is invalid, the change is refused (`not_configured`) until
root corrects it. **From then on the setting is no longer read**, and the `isolation` check asks to
remove it.

**On a local environment, the list is that setting**, which `trust add|remove --actor operator` writes. You and
the agents share one account there: the list is a reminder, not a control.

RPC arguments of `trust.add` and `trust.remove`: `repository`. The three commands answer:

```json
{"repositories":["github.com/acme/demo-site"],"source":"operator","shared":true,"problem":null}
```

`source` is `operator`, or `settings` for `SPILLWAY_TRUSTED_REPOS`. `shared` says whether a task at the
highest level still requires isolation for these repositories; it is `null` under the operator account,
which cannot look at the projects. `problem` says why the list cannot be used.

### Agents in containers

For a project whose definition has `agents.isolation = "container"` and an image pinned by digest
(`agents.image`, or the image of the role). `agent start` answers `not_configured`, saying what is
missing, until the operator has done this:

1. **Images.** Pull the project's image and the gateway's with the container engine, under the agent
   account. `spillway-env` never pulls one. The project's image needs `/bin/sh`.
2. **Provider.** Say how the provider runs in a container, in `providers.toml`:

   ```toml
   [providers.example.container]
   program = "/opt/example-agent"           # the file or the folder of the program, seen at /agent
   command = ["/agent/bin/example", "{model}", "{role}", "{instructions}"]
   key = "EXAMPLE_API_KEY"                  # optional: the variable that gets the key
   key_file = "/etc/spillway/keys/example"  # readable by the agent account
   ```

   The folder of the program is mounted read-only and nothing wider is accepted: not a home folder, nor
   `/usr`, nor `~/.config`.
3. **Domain names.** List what agents may reach in `egress.toml`, beside the settings file (root's on a
   remote environment). Without the file, nothing is reachable, not even the provider.

   ```toml
   domains = ["api.example.com", "*.docs.example.com"]
   ```

**What the agent has**: the worktree at `/workspace`, its program, its instructions (a
read-only file) and its brief on standard input, its key,
the variables listed above, `/tmp` and its home folder in memory. **What it does not have**: the Git data
(no `git` command works), any other folder, the engine, a route to a network. HTTPS goes through the
gateway (`HTTPS_PROXY`), port 443 of the listed names only. Each refusal ends up in `agent logs`.

**Its work is committed for it**, on the environment, once its container is gone and only when it ends
with status 0. The message is `commit_message` in the file named by `SPILLWAY_AGENT_REPORT`
(`{"tokens_in":1,"tokens_out":2,"commit_message":"feat: …"}`, 4000 bytes at most). Otherwise its changes
stay in the worktree, for the next attempt. Repositories it created are left out.

**Limits**:

- `workspace.up` and `workspace.down` of the project do not run: they are free commands, on files an
  agent wrote. The project [declares its containers](#application-of-an-isolated-project) instead.
  `workspace up` answers `not_configured` when it only declares a command.
- A project with submodules is refused.
- `agent logs` gives the last 5000 lines once the session has ended.
- A listed domain is a way out for whatever the agent can read. Keep the list short.
- Filters of the environment's own Git configuration, such as LFS, run on files the agent wrote.

### Agents in a sandbox

For a project whose definition has `agents.isolation = "sandbox"`. The agent runs the programs installed
on the environment, without an image, and sees the same files and the same way out as [in a
container](#agents-in-containers): `/workspace`, `/agent`, the listed domain names only, its work committed
for it. The environment's `/usr` is read-only; the home folders, `/run` and the settings do not exist for it.
Linux only. On WSL 2 it has not been tried yet: whether an agent can start a Windows program, which would run
outside the sandbox, is not known. Until then, turn that off there: `enabled=false` under `[interop]` in `/etc/wsl.conf`.

The operator prepares the environment once. Until then `agent start` answers `not_configured`, saying what
is missing, and `environment check` says it too as soon as a project asks for this mode:

1. **bubblewrap** 0.8 or later (package `bubblewrap`), and a session of the service manager for the agent
   account (`loginctl enable-linger`), which applies the limits (`SPILLWAY_AGENT_CONTAINER_*`).
2. **On Ubuntu 24.04**, AppArmor forbids it by default. Ubuntu 26.04 already allows it: add nothing there.
   On 24.04, allow this program only, as root, in
   `/etc/apparmor.d/bwrap`, then run `apparmor_parser -r /etc/apparmor.d/bwrap`:

   ```
   abi <abi/4.0>,
   include <tunables/global>
   profile bwrap /usr/bin/bwrap flags=(unconfined) {
     userns,
   }
   ```

   Do not turn the restriction off for the whole system.
3. **Provider and domain names**: `[providers.<name>.container]` and `egress.toml`, as
   [for containers](#agents-in-containers). No image is needed.
4. **Tools installed outside `/usr`**: list their folders in `sandbox.toml`, beside the settings file
   (root's on a remote environment). Every sandbox of the environment sees them, read-only, at the same
   path. A project cannot add one.

   ```toml
   folders = ["/opt/node-22", "/home/agent-account/.rustup"]
   path = ["/opt/node-22/bin"]                                  # before the system's, in PATH
   env = { RUSTUP_HOME = "/home/agent-account/.rustup" }
   ```

   A folder that holds more than programs is refused: a home folder, `/etc`, `/opt`, `~/.config`,
   `~/.cargo` (its `bin` is accepted). So is a folder that is missing.

**Limits**, beside [those of containers](#agents-in-containers):

- The agent can read all of `/usr`: put no secret there. Two projects share the versions of its tools.
- It talks to the environment's kernel directly: keep it up to date.
- `/tmp` and the home folder are in memory, 256 MiB each, and count in the limit of the agent.
- Only the 64-bit programs of the environment run.
- The applications of the project are containers, and need the container engine.

### Application of an isolated project

`workspace up` creates the containers that the worktree declares:

```toml
[workspace.containers.app]
image = "docker.io/library/node:22@sha256:<digest>"
command = ["npm", "run", "dev"]
worktree = "read-write"      # the branch's files, in /workspace
port = 3000                  # this container serves the URL; exactly one does
tmpfs = ["/tmp"]

[workspace.containers.db]
image = "docker.io/library/postgres:17@sha256:<digest>"
env = { POSTGRES_HOST_AUTH_METHOD = "trust" }
volumes = { data = "/var/lib/postgresql/data" }
tmpfs = ["/run/postgresql", "/tmp"]
capabilities = ["CHOWN", "DAC_OVERRIDE", "FOWNER", "SETGID", "SETUID"]
```

- **Images** are pulled by the operator, under the agent account, with the gateway's. `workspace up`
  names the one that is missing.
- **Network.** The containers reach each other by name (`db:5432`) and nothing else: neither the
  Internet, nor another workspace, nor the environment. The application must listen on every interface
  (`0.0.0.0`). Install the dependencies in the worktree with the agent, whose gateway lets the listed
  domain names through.
- **Files.** The root file system is read-only. Give a volume or a `tmpfs` to each folder that is
  written to. Volumes are kept by the next `workspace up` and removed by `workspace down`.
- **Limits.** Each container has the environment's (`SPILLWAY_WORKSPACE_CONTAINER_*`).
  `[workspace.limits]` can lower them, not raise them. All of them together also stay under the
  workspace's ceiling (`SPILLWAY_WORKSPACE_CPUS`, `SPILLWAY_WORKSPACE_MEMORY`), however many there are:
  above it, the kernel stops one of their processes, and the engine does not always say that memory was
  the reason. The number of processes is limited per container only.
- **Start.** The one that serves starts last, without waiting for the others to be ready: it has to
  try again until they are. A container that stops is not started again.
- `workspace up` answers `busy` while an agent works in the workspace.
- **Back to `standard`.** The next `workspace up` removes these containers, then runs the project's command.
  The volumes stay until `workspace down`.

These containers get `SPILLWAY_WORKSPACE_SLUG`, `SPILLWAY_WORKSPACE_HOST` and `SPILLWAY_WORKSPACE_URL`.
No approval is asked for: nothing of the project runs on the environment.

## Definition and tests at the base branch

```bash
spillway-env project definition <project> [--base <branch>]
spillway-env project run-settings <project> [--base <branch>]
spillway-env workspace tests-start <slug> --base <branch>
spillway-env workspace tests-show <slug> [--tail <n>]
```

`project definition` gives the `commit` of the base branch (by default the remote's), the text of
`.spillway/project.toml` (`null` when there is none) and the agent `overlays` there. It reads only
those files, from Git's objects: the caller names no path, no link is followed, an overlay
declared outside `.spillway/` or above 32 KiB is listed in `omitted`. `lock` is `null` when the
branch has no `.spillway/lock.toml`, else `{"version": …}`, the Spillway version it pins (`null`
when the file does not give one). `rules` is the text of `.spillway/rules.toml`, `null` when there
is none. `--fetch` updates the clone first.

`project run-settings` gives how a runner prepares the runs of the project, from the `runs` section of
the definition there: `runner_project` (its name on the runner), `repository`
(which one it is, from the `origin` of the clone, `null` when that is a local path), `prepare`, `env` and `env_template`
(`path` and `content`, 64 KiB at most). Without `--json` it prints `input`, what `runq-remote declare`
sends to the runner.

`workspace tests-start` (operator, orchestrator; the actor is declared, not verified) runs
`tests.unit.command` then `tests.e2e.command` of the definition **at the base branch**, through
`runq-remote` from the worktree, in the background. Each command needs the operator's approval, as
`up` and `down` (`project approve`, names `tests.unit` and `tests.e2e`), which covers the files its
argv names. The worktree must be
clean. `tests-show` gives `state` (`running`, `exited`), the `commit` tested, the end of the output
and the `outcome`:

| `outcome` | Meaning |
| --- | --- |
| `passed` | every declared command ended with status 0 |
| `none` | the project declares no test |
| `red` | a command ran to its end with a status other than 0, whatever the number: the runner said `runq: end of …: code N, done` |
| `runner_unreachable` | status 69 without that line: nothing ran |
| `timeout`, `cancelled` | status 124 or 130 without that line |
| `error` | `runq-remote` or the runner failed (refused request, any status without the runner's end line), or the run was lost |

### The tests without a runner

On a workstation with no runner attached (`SPILLWAY_RUNNER` not set, no `runq-remote`), `workspace tests-start`
runs the same commands in a container of that machine. A runner always comes first once there is one, and a
remote environment never does this. The runs of the rules still need a runner.

Needed once:

1. an image in the definition, at the base branch: `runs.image`, else `agents.image`, pinned by digest, with
   the tools of the project in it;
2. that image and the one of the gateway on the machine: nothing is pulled by itself. The error names the one
   that is missing, for example `podman pull <image>`;
3. the domain names that `runs.prepare` and the tests reach, such as the registry of a package manager, in
   `egress.toml` ([agents in containers](#agents-in-containers)).

Each run has a checkout of its own at the tested commit, removed at its end: `runs.prepare` first, then the
commands, with `runs.env` and `runs.env_template` as on a runner. One run at a time for the whole machine, the
others wait for their turn. The limits are those of an agent (`SPILLWAY_AGENT_CPUS`, `_MEMORY`, `_PIDS`), and a
command is stopped after 3 hours. The output is there once a command has ended.

**What the container does not have**: the files that Git does not know (`.env`, keys), the Git data (no `git`
command works), any other folder, the application of the workspace, the engine, and a route to a network
other than the listed names. End-to-end tests must start what they test.

## Runs of the rules

Used by the orchestrator for the [rules](orchestrator.md#rules) of a project:

```bash
spillway-env project refs <project>
spillway-env rule start <project> <rule> --base <branch> --commit <sha> --id <id>
spillway-env rule show <id> [--tail <n>]
```

`project refs` lists the branches and pull requests of the forge with their commit
(`git ls-remote`, with the deploy key). `rule start` (operator, orchestrator) runs the `run` of the
rule, read **at the base branch**, on the given commit through `runq-remote`, in the background and
in a worktree of its own: it takes no workspace and leaves no branch. The same `id` again starts
nothing more. `rule show` gives the `state`, `outcome`, `exit_code` and end of the output, as
`tests-show`. A run is forgotten after 7 days.

## Approval of project commands

Approval takes two steps. The first command shows the commands and one fingerprint of what it
shows (the project, every argv and the files covered), and approves nothing. Read them **and the
files**, then run the second with that fingerprint: everything is read once, compared, and what
was compared is saved. If a command or a file changed since you read them, nothing is approved
(`command_not_approved`): read them again.

**On a remote environment, approvals belong to the operator account**
([`SPILLWAY_OPERATOR_USER`](../../scripts/vps-dev-setup/README.md#operator-account)). The two home
folders are closed to each other, so the agents' account hands over a copy, and the operator
approves that copy from the workstation (`dev` and `dev-operator` are the two accounts of the same
machine):

```bash
ssh dev spillway-env project review demo-site --contents --json > review.json
ssh dev-operator spillway-env project approve --from - < review.json    # read what it shows
ssh dev-operator spillway-env project approve --from - --fingerprint <shown> < review.json
```

- `project review [<project>] [--workspace <slug>] [--pending] [--contents]` changes nothing. It
  gives the commands of a project, or of every project and workspace, with their covered files;
  `--pending` keeps those that are not approved, `--contents` adds the text of the files.
- **Read the output of the operator's command, not the file or what `review` prints**: anything
  the agents' account gives may be forged. `approve --from` computes each fingerprint itself from
  the copy it displays. It shows the content of the files, control characters made visible; a file
  that is not text, or is too large, is given by its SHA-256 only, and says so. A copy that leaves
  out the content of another file is refused.
- What is approved is what was displayed. If the copy lied, what the environment later runs has
  another fingerprint and is not approved.
- One copy may hold the commands of several projects: one fingerprint approves the batch, or
  nothing of it.
- Removing or moving a repository sets its earlier approvals aside. That record belongs to the
  agents' account, which can undo it: what comes back then is only what the operator did approve.
- `--actor operator` grants nothing there: any other account gets `not_permitted`.

Approvals are in `/var/lib/spillway/operator/approvals.json`, which every account reads and only the
operator writes. `setup`, run as root, creates that folder, and refuses an operator account that is
also the agents'. An approval counts only if the folder, its parent and the file belong to that
account or to root, and neither their group nor others can write them; a link is not followed.
Anything else is "not approved". The check `approvals` of `environment check` says what is wrong.
**Approvals given before this version are not taken over: approve the commands again.**

**On a local environment**, everything runs under one account:

```bash
spillway-env project approve <project> [--workspace <slug>] --actor operator
spillway-env project approve <project> [--workspace <slug>] --fingerprint <fingerprint> --actor operator
```

`--from` works there too, with `--actor operator`: it approves only the commands of the copy, as the
[desktop application](desktop.md#approving-commands) does.

There the actor is declared, not verified, and the approvals are in
`~/.local/state/spillway/approvals.json`. This stops an unreviewed change from running; it is a
reminder, not a control against an agent of the same account. Do not leave the orchestrator
running unattended there.

A `workspace.up` or `workspace.down` command runs on an environment only if its exact argv, with
the content of the files it covers, was approved there. The command of a rule (`rules.<name>`)
follows the same rule, with the files as they are at the commit it runs on. Otherwise it never
runs:

- `up` fails with `command_not_approved` and leaves a `failed` workspace with its worktree.
  `details` holds `project`, `command`, `argv`, `files` and `fingerprint`, and the message gives
  the command to run;
- `down` **still removes the workspace** (route, containers, volumes, networks, worktree), with a
  `command_not_approved` warning. What the project's command would have cleaned up elsewhere, for
  instance a database outside the workspace, may remain. Uncommitted changes are still refused
  without `--force`.

`project approve` reads the definition of the clone's checkout, or with `--workspace` that of
the workspace's worktree. It prints every argument of both commands, whole, in ASCII (other
characters as `\u{...}`), the covered files with their SHA-256, and once approved stores one
fingerprint for each command. The last 16 approvals of each command are kept, so that branches may
declare different commands. Removing or moving a repository forgets them. RPC arguments of
`project.approve`: `project`, `workspace`, `fingerprint`, or `commands` (those of a
`project.review` answer) and `fingerprint`; the result holds `commands` (with `files`),
`fingerprint` and `approved`.

**What an approval covers.** Changing one of these files asks for a new approval:

- the files of the worktree that the argv names: its program when it is a path, an argument that is
  the path of a file (`sh scripts/up.sh`), also after a `=` (`--file=compose.yaml`);
- for `up` and `down`, what the project lists in `workspace.reads`: files, and folders with
  everything in them. A listed file that does not exist is covered too: creating it asks again.

Spillway does not know what a tool reads by itself. `make up` or a compose command reads files that
its argv does not name, and a script may call another one: **list them**, or they can change without
a new approval. `project approve` says so for a command that covers no file.

```toml
[workspace]
up = ["podman", "compose", "up", "--detach", "--build"]
reads = ["compose.yaml", "Containerfile", ".spillway/scripts"]
```

A covered file that is a link out of the worktree, cannot be read, or is above 32 MiB (128 MiB and
1,000 files for one command) fails with `hook_failed`: the command never runs, and `down` removes
the workspace without it. Not covered: the program found in `PATH`, a file outside the worktree
that the argv names, an image. The files are read right before the command starts, not locked: a
process of the same account that changes one at that very moment is not seen.

An approval given before 2026-12-26 stays valid only for a command that covers no file. The others
have to be approved again.

## CPU and memory history

```bash
spillway-env metrics install
spillway-env environment history --from 2026-12-21T00:00:00Z --to 2026-12-22T00:00:00Z [--step 300]
```

`setup` installs the collector on a local environment; elsewhere, run `metrics install`. It
writes the user unit `~/.config/systemd/user/spillway-env-metrics.service`,
enables it and (re)starts it. No root is needed. The unit runs the binary that installed it:
run it again if the binary moves. A user service stops when the account's last session ends:
on a server, enable lingering for the account (`loginctl enable-linger`), as for the proxy.

The service runs `spillway-env metrics collect`: one sample every 10 s, one line per minute in
`~/.local/state/spillway/metrics/YYYY-MM-DD` (UTC, mode 600):

```text
<minute, Unix seconds> <cpu mean %> <cpu max %> <memory mean bytes> <memory max bytes> <samples>
```

Stopping or restarting it loses the minute being sampled. Day files older than
`SPILLWAY_METRICS_RETENTION_DAYS` are removed, counted from the previous day of collection, so
that a wrong clock does not erase the history. `environment check` has the check `metrics`,
which fails while the service is not active; it blocks nothing.

`environment history` (`from`, `to` and `step` in a request) answers
`{"from","to","step","points":[{"time","cpu_percent_mean","cpu_percent_max",
"mem_used_bytes_mean","mem_used_bytes_max"}]}`. A point covers `step` seconds from its `time`,
the first at `from`; it gathers the minutes that start in that span, means weighted by their
samples. A span without any has no point. `step` is 60 at least and by default. There are at
most 2000 points: a step too small for the period is not refused but raised to the smallest
whole number of minutes that fits, and `step` in the answer is the one used.

## Runs of a runner

```bash
spillway-env run list [--project <project>] [--limit <n>] [--json]
spillway-env run output <id> [--tail <n>] [--json]
```

Both only read the state of the [run queue](../../specs/spec-runq.md), on an environment with the
`runner` role (any other answers `invalid_request`). Its folder is `SPILLWAY_RUNQ_HOME` in the
settings, `~/runq` without it. A missing or unreadable queue is an error (`not_configured` when it
is not installed), never an empty list.

`run.list` (arguments `project` and `limit`, 50 by default and 500 at most) gives `runs`, the
last to arrive first:

| Field | |
|---|---|
| `id`, `project` | as the queue knows them |
| `commit` | the snapshot that ran; `null` for a run made by a `runq` that did not record it |
| `task` | the label the client gave, may be empty |
| `state` | `waiting`, `running`, `done` (status 0), `failed` (any other), `cancelled`, `timeout`, `disconnected` |
| `exit_code` | `null` until the run ends; 124 for `timeout`, 130 for `cancelled` and `disconnected` |
| `started_at`, `finished_at` | UTC; `null` when not reached |
| `source` | the name the runner gave to the client that sent the run. On a runner installed by hand, its address; `local` for a run started on the runner itself |

A run cancelled before it started leaves no trace. The history is read over its last 4 MiB.

`run.output` (arguments `id`, and `tail`, 200 by default and 5000 at most) gives `lines`,
`truncated` (earlier output was left out: beyond `tail`, or beyond the last 2 MiB) and `expired`
(the run is known but its log was rotated out). A run that waits has no line yet. An id nobody
knows is `unknown_run`. The output comes from the code of the project: it is **untrusted**,
returned as is in JSON, to show as plain text and never as HTML. Without `--json`, control
characters are removed.

## Attempt journal

```bash
spillway-env journal export [--since YYYY-MM-DD] [--json]
```

RPC: `journal.export`, argument `since` (optional). It returns the events of the
[attempt journal](spillway-log.md) of this account, for the
[weekly review](weekly-review.md) on the workstation:

```json
{"events": [{"v": 1, "event": "start", "...": "..."}], "skipped": 0}
```

It is read-only. `skipped` counts the unreadable lines of the whole journal. With `since`, an
attempt is returned whole or not at all, by the day it started (UTC); an event whose start is
not in this journal, and an approval, go by their own day. Without a journal the list is
empty; a journal that cannot be read is a `runtime_error`. Without `--json`, the events are
printed as journal lines.

## Call journal

Every call that changes something or is the operator's only adds one line to the call journal
when it ends, refusals and failures included. Reads are not recorded. A `project approve` line with a `fingerprint` in
its arguments is an approval; without one, the commands were only shown. It is not the
[attempt journal](#attempt-journal), and no command reads or collects it.

| Caller | File |
|---|---|
| the account of the environment | `~/.local/state/spillway/calls.jsonl` |
| root | `/var/lib/spillway/calls.jsonl` (never in the home folder of another account) |

```json
{"v":1,"at":"2026-12-23T10:15:30.007Z","actor":"operator","command":"workspace.down",
 "target":"demo-site-fix-login","args":{"slug":"demo-site-fix-login","force":true},
 "code":"session_mismatch","duration_ms":41}
```

| Field | Content |
|---|---|
| `v` | 1 |
| `at` | when the call started, UTC |
| `actor` | the declared actor |
| `command` | as in the RPC form; also `setup`, `install`, `self-update`, `metrics.install` |
| `target` | the workspace slug or the project, else the path or route host; may be `null` |
| `args` | only the arguments below |
| `code` | `ok`, or the error code |
| `duration_ms` | |

| Command | Arguments kept |
|---|---|
| `workspace.up` | `repo`, `branch`, `base` |
| `workspace.down` | `slug`, `force` |
| `worktree.remove` | `path`, `force` |
| `route.remove` | `address`, host only |
| `repo.prepare` | `rotate` (the project of the URL is the `target`; the URL is never kept) |
| `repo.clone`, `identity.setup` | none |
| `repo.remove` / `repo.move` | `project`, `force` / `project`, `group` |
| `group.set`, `group.sync` | `name` |
| `project.approve` | `project`, `workspace` |
| `trust.add`, `trust.remove` | `repository` |
| `environment.request-*` | `max_workspaces`, `max_runs`, `version`, `roles`, `runner` |
| `setup` / `install` | `name`, `port`, `runner` / `version`, `roles` |
| `metrics.install`, `self-update` | none; a `self-update` with nothing to do is not recorded |

A value that is not a short plain name or path is kept as `[invalid]`, one that looks like a
credential as `[redacted]`: a safety net, not a guarantee.

The file is mode 600. At 10 MiB it becomes `calls.jsonl.1`, replacing the former one.
`calls.jsonl.lock` next to it serialises the writers. A link, or anything but a regular file in a
folder of the writing account, is refused. A journal that cannot be written is a warning on stderr
and never changes the result. Not recorded: a request that cannot be read or names no known
command, an `rpc` call made as root (its request is not read), and a call that is killed. The
agents' account can rewrite its own journal: it helps to understand what happened, it is not proof.

## Requests and the update service

On a remote environment the settings and binaries belong to root. The agent account can only
drop a request, which the root service `spillway-env-update` checks again and applies:

```bash
spillway-env environment request-limit --max-workspaces 3     # or --max-runs
spillway-env environment request-update 1.2.3
spillway-env environment request-roles dev,runner
spillway-env environment request-runner --none                # or a name
```

RPC arguments: `max_workspaces` or `max_runs`, `version`, `roles`, `runner` (or `null`). The
answer is `{"request":{"kind","value","state":"pending"}}`, with the current `limits` for
`request-limit`. A new request replaces the one of its kind. `environment info` gives
`update`: `{"version","state","message"}` of the last update asked for or made by the service,
with `state` one of `pending`, `waiting`, `done`, `refused`, `failed`; else `null`. The
outcome of the other requests is in `/var/lib/spillway/status/` and in the service's journal
(`journalctl -u spillway-env-update`).

Refusals, with their reason:

- a limit above its ceiling (`limit_above_ceiling`), fewer workspaces than exist, no run
  allowed while runs are queued;
- a version that is not newer, or a pre-release (`update_refused`);
- roles: none left, `sensei`, removing `dev` while workspaces exist, removing `runner` while
  its queue is not empty or cannot be read, or a keys file of the account of the runs or of the
  agents (`/etc/ssh/authorized_keys/<account>`, managed by root, or `~/.ssh/authorized_keys`)
  holds a `runq-gate` key (a `dev` environment is attached);
- a runner: an environment cannot check the role of another, so only `null`, the runner
  already attached, or itself (with the `runner` role) is accepted. To attach another one,
  root runs `runq-client-setup.sh` for the key and edits `SPILLWAY_RUNNER`.

Adding the `runner` role only declares it: `environment check` fails its `queue` check until root
runs [`bootstrap.sh`](../../scripts/vps-dev-setup/README.md#run-queue-install-a-runner), which creates
the account of the runs and the queue.

Adding the `orchestrator` role installs `spillway-orchestrator` at the version in place;
removing it deletes the binary.

### The service

Root's `setup` installs `spillway-env-update.service`, `.path` (a request arrived) and
`.timer` (every 5 minutes), when `/usr/local/bin/spillway-env` and the agent account
(`--agent-user`, `spillway-agent` by default) exist. The service runs
`spillway-env self-update` as root.

It installs **nothing** until root puts the public
[minisign](https://jedisct1.github.io/minisign/) key of the releases in
`/etc/spillway/release.pub`. A release must then carry `checksums.txt.minisig`, a signature of
`checksums.txt` whose trusted comment holds `v<version>`. The operator signs it before
publishing: see [releases](releases.md). The same file makes
[`install`](install.md#the-signature-of-the-release) check that signature.

- The signature is checked, then the checksum of each binary. Only binaries already in
  `/usr/local/bin` are updated, never to an older version. Releases exist for Linux x86_64
  and ARM64.
- It switches only when no agent runs and no workspace command is in progress. An agent is a
  process of the agent account named `claude`, `codex`, `gemini`, `vibe`, `aider` or
  `opencode`, or with `SPILLWAY_MODEL` set to a model.
- Each new binary must answer with its version before and after the switch, else all come
  back. The previous files stay as `<name>.previous`.
- Once a day, `SPILLWAY_AUTO_UPDATE` decides what it takes by itself: `patch` (default) the
  newest of the same minor version, `minor` of the same major, `off` nothing. A release that
  failed is not retried by itself.

## Key of a remote orchestrator

`spillway-env gate orchestrator <project>...` is the forced command of the SSH key of a
[remote orchestrator](orchestrator.md#a-remote-orchestrator). It reads the command line the client
asked for (`SSH_ORIGINAL_COMMAND`) and never runs it: only `spillway-env version` and
`spillway-env rpc`, exactly, are answered. An `rpc` request must have the actor `orchestrator` and
one of the commands the scheduler uses: workspaces, sessions, tests and rules, never an approval, a
repository, a role or a limit. It must also be about one of the projects named: `<project>`, if only one
here has this name, or `<group>/<project>`. `repo.list` and `workspace.list` leave the others out.
Without a project, the line opens nothing. Anything else is `not_permitted`. The other keys of the account are not
concerned.

## RPC form

`spillway-env rpc` reads one JSON request on stdin (64 KiB at most, 512 KiB for `agent.start`), up to its end. Over SSH
the remote command line is a constant, so nothing needs quoting:

```bash
echo '{"contract":1,"command":"environment.info","actor":"operator","args":{}}' \
  | ssh dev-server-1 spillway-env rpc
```

| Field | | |
|---|---|---|
| `contract` | required | integer, the contract of the caller |
| `command` | required | `<group>.<verb>`, or `version` |
| `actor` | optional | as above; `unknown` when absent |
| `args` | optional | object; an argument the command does not know is refused |

The last line of stdout is the result:

```json
{"ok":true,"contract":1,"data":{}}
{"ok":false,"contract":1,"error":{"code":"not_configured","message":"...","details":{}}}
```

| Exit status | Meaning |
|---|---|
| 0 | success |
| 1 | failure, described by `error` |
| 2 | invalid request or usage |
| 3 | incompatible contract (`details.contract_min`, `details.contract_max`) |

255 is left to SSH: treat it, a time-out, or a last line that is not a result as
"environment unreachable".

`spillway-env version` needs no configuration and prints one line whose four fields never
change (`name`, `version`, `contract_min`, `contract_max`), with or without `--json`. Call it
first.

## Settings

`KEY=VALUE` lines, read as data and never executed. A remote environment has
`/etc/spillway/environment.conf` (root, 644); it wins whenever it exists. Otherwise the
environment is local and reads `~/.config/spillway/environment.conf`. The caller's variables
do not replace them.

| Key | Default | Used for |
|---|---|---|
| `SPILLWAY_ENV_NAME` | none, required | name of the environment |
| `SPILLWAY_DEV_DOMAIN` | required if remote; local is `localhost` | workspace URLs |
| `SPILLWAY_OPERATOR` | none | Git identity |
| `SPILLWAY_OPERATOR_USER` | `spillway-operator` | Unix account of the operator: no agent or project command runs under it, and [approvals](#approval-of-project-commands) are its |
| `SPILLWAY_MAX_WORKSPACES`, `..._CEILING` | 4, 4 | workspace limit |
| `SPILLWAY_MAX_RUNS`, `..._CEILING` | 1, 4 | parallel runs (`runner` role) |
| `SPILLWAY_AUTO_UPDATE` | `patch` | `off`, `patch` or `minor` |
| `SPILLWAY_ROLES` | not declared | `dev`, `runner`, `orchestrator`, `sensei`, comma-separated |
| `SPILLWAY_RUNNER_USER` | none | account of the runs (`runner` role), written by `bootstrap.sh` |
| `SPILLWAY_RUNQ_HOME` | `~/runq` | folder of the run queue (`runner` role), written by `bootstrap.sh` |
| `SPILLWAY_HOOK_TIMEOUT_SECONDS` | 300 | time limit of a project command that asks for none, 1 to 86400 |
| `SPILLWAY_HOOK_TIMEOUT_MAX_SECONDS` | 1800 | most a project command gets, 1 to 86400 |
| `SPILLWAY_RUNNER` | none | runner a `dev` environment offloads its runs to |
| `SPILLWAY_ROOT` | `~/spillway` | folder of the projects |
| `SPILLWAY_EDGE_NETWORK` | `edge` | network shared with the proxy |
| `SPILLWAY_PROXY_PORT` | 8880 | local only: port of the proxy, in the URLs |
| `SPILLWAY_TRUSTED_REPOS` | none | repositories whose agents may run in the `standard` mode, as `github.com/owner/repo`, comma-separated. On a remote environment, read only until the operator account [keeps the list](#trusted-repositories) |
| `SPILLWAY_AGENT_CONTAINER_CPUS`, `..._MEMORY`, `..._PIDS` | 2, `4g`, 512 | limits of the container or the sandbox of an isolated agent |
| `SPILLWAY_WORKSPACE_CPUS`, `SPILLWAY_WORKSPACE_MEMORY` | 2, `2g` | ceiling of all the containers of an isolated workspace together |
| `SPILLWAY_GATEWAY_IMAGE` | a `distroless/cc` image | image of the gateway of isolated agents, pinned by digest; the message of `agent start` names the default one |
| `SPILLWAY_METRICS_RETENTION_DAYS` | 30 | days of CPU and memory history, 1 to 365 |

The names used before the `SPILLWAY_` prefix (`ENV_NAME`, `MAX_WORKSPACES`...) are still read,
with a warning on stderr; the new name wins.

`setup` writes `SPILLWAY_ROLES` when it is missing (`sensei,dev` on a local environment, `dev`
on a remote one) and `SPILLWAY_RUNNER` with `--runner <name>`; it never replaces either. On a
remote environment it is run by root, on a file root has already made, and also installs the
[update service](#requests-and-the-update-service) and the folder of the operator's
[approvals](#approval-of-project-commands):

```bash
spillway-env setup --runner runner-1     # as root; --runner and --agent-user are optional
```

While no role is declared, `environment info` answers `roles: null` and `environment check`
runs the `proxy` and `isolation` checks. The `queue` check runs where the `runner` role is
declared.
