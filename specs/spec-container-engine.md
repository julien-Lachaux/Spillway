# Spec: the container engine abstraction (Podman adapter)

Date: 2026-12-21. Status: **proposed**. Area: the Rust programs (`spillway-env` first). Written
from the Trello card "Specify the container engine abstraction (Podman adapter)".

Every choice below that is not a decision quoted from `contexte.md` is a proposal for the
operator to confirm. The open questions (section 11) are listed, not decided.

## 1. Why

Decision (2026-12-11, "Conteneurisation"): the container engine is **interchangeable behind an
abstraction**. Podman is the only implemented option; Docker, Kubernetes or others may be added
later. **No Podman-specific behaviour outside its adapter.**

Decision (2026-12-11, "Sécurité de la définition"): the commands a project declares (start,
tests) **only run in containers**, never directly on the environment; their first execution
goes through a human validation.
Amended 2026-12-21 (operator): workspace commands (`workspace.up`, `workspace.down`) are the
exception; they drive the engine, so they run on the environment under the agent account.

Decision (2026-12-21, operator): the engine is chosen **per environment**, not per project. Each
environment runs one engine, set in its configuration; a project does not pick an engine.

Decision (2026-12-21, operator): compatibility is judged on **capabilities**, never on the engine
kind. A project declares the capabilities it requires (project definition,
`container.requires`); a workspace is only created, and work only overflows, on an environment
whose engine offers all of them (section 5).

Today Podman is called directly from the Bash setup area under `scripts/` (section 3 gives
paths relative to that area). Before the Rust `spillway-env` replaces those scripts, this spec
fixes the seam: one Rust trait, one Podman adapter that does what the scripts do today, one fake
engine for tests, and the security criteria that every adapter must meet.

## 2. Scope

In scope: the engine trait and its types, capability discovery, the Podman adapter (mapping of
today's behaviour), how `spillway-env`, containerised agents and runner runs use the trait,
`workspace.down` cleanup, security acceptance criteria, tests.

Out of scope: installing the engine on an environment (machine setup: subordinate ID ranges,
cgroup delegation, packages, stays with setup), the proxy itself (Traefik and its routes), the
agent container card (one container per agent, referenced in section 7.2 only), the runner queue
(runq, task T4 of the handover; no runq spec exists yet, referenced in section 7.5 only).

Nothing here depends on a project's technology (language, framework, build tool). Vocabulary:
environment, project, workspace, runner, run.

## 3. What Podman does today (Bash)

| Script | Podman behaviour today | Where it goes |
| --- | --- | --- |
| `vps/podman-setup.sh` (root) | Installs Podman, pasta, uidmap, catatonit; subordinate UID/GID ranges for the agent account; checks cgroup v2 and cgroup delegation; prints `rootless`, `cgroup`, `manager`, `network` from `podman info`. | Setup stays outside the trait. What it prints becomes **capability discovery** (section 5) and `environment.check`. |
| `agent/traefik-setup.sh` (agent) | Refuses unless `podman info` says rootless. Creates the shared **edge network** (Quadlet `edge.network`, name `edge`). Runs the proxy as a rootless Quadlet container on `edge`, image pinned by digest, read-only root filesystem, `DropCapability=ALL`, `NoNewPrivileges`, `--memory=256m --cpus=1 --pids-limit=256`, secrets mounted as files. Routes are files: **no engine socket is exposed to the proxy**. | The edge network: `ensure_network` (section 4) and a check. Quadlet and systemd units are Podman-specific: they stay in the Podman adapter's setup part. The proxy's hardening is the security baseline of section 9. |
| `bin/spillway-env.sh` `workspace up` | Runs the project hook with `SPILLWAY_EDGE_NETWORK`; the project names its containers with the workspace prefix and attaches its web entry point to the edge network with the alias of the web container (`ws-<slug>-web` since 2026-12-19). | Unchanged contract for projects. `spillway-env` reads back what was started with `list_containers` by selector. |
| `bin/spillway-env.sh` `workspace down` | After the hook: `podman rm -f`, `podman volume rm -f`, `podman network rm -f` on every object whose name matches `^<prefix>-<slug>-`. | `Workspace cleanup` (section 7.1), on the trait. |
| `bin/spillway-env.sh` `workspace ls` | Counts running containers by name prefix. | `list_containers`. |
| `bin/spillway-env.sh` `workspace stats` | `podman stats --no-stream`, table of name, CPU %, memory, PIDs. | `stats`. |
| `verify/verify-podman.sh` | Podman ≥ 5, rootless, cgroup v2, systemd cgroup manager, netavark, subordinate range mapped; CPU (`cpu.max`), PID (`pids.max`) and memory (OOM kill) limits really enforced. | End-to-end tests of the adapter (section 10). |

Gaps between this worktree's Bash and the decisions, noted for the Rust version (not fixed by this
spec):

- The Bash in the repository uses the prefix `ws-<slug>` with a 40-character slug; the
  decision (2026-12-19) is `ws-<slug>`, slug **at most 53 characters**, so that the alias
  `ws-<slug>-web` fits in one 63-character DNS label.
- Observed read-only on a running environment (2026-12-21): Compose names networks and volumes
  `<compose-project>_<name>` (underscore). The `down` filter `^<prefix>-<slug>-` does not match
  them, so a workspace leaves networks and volumes behind; dozens of orphaned volumes from earlier
  workspaces were present. Section 7.1 fixes the rule.
- Observed on the same environment: workspace containers have memory and PID limits but **no CPU
  limit**, and keep the engine's default capability set. Section 9 makes both a requirement.
- The rootless Podman API socket of the agent account is active (`podman.socket`). It is not
  mounted into any container; section 9 keeps it that way.

## 4. The trait

Proposed in Rust, async (`async fn` in traits, Rust ≥ 1.75), object-safe through a boxed future
or `async_trait` (implementation choice). Names are proposals.

```rust
/// One container engine on one environment. Implemented by `PodmanEngine` and by `FakeEngine`.
pub trait ContainerEngine: Send + Sync {
    /// Static identity: "podman", "fake", later "docker", "kubernetes".
    fn kind(&self) -> EngineKind;

    // Discovery and health
    async fn capabilities(&self) -> Result<Capabilities, EngineError>;
    async fn check(&self) -> Result<Vec<EngineCheck>, EngineError>;

    // Images
    async fn ensure_image(&self, image: &ImageRef, policy: PullPolicy) -> Result<ImageId, EngineError>;

    // Containers
    async fn create(&self, spec: &ContainerSpec) -> Result<ContainerId, EngineError>;
    async fn start(&self, id: &ContainerId) -> Result<(), EngineError>;
    async fn stop(&self, id: &ContainerId, grace: Duration) -> Result<(), EngineError>;
    /// Take away the restart policy of a container, running or not.
    async fn disable_restart(&self, id: &ContainerId) -> Result<(), EngineError>;

    async fn remove(&self, id: &ContainerId, opts: RemoveOpts) -> Result<Removed, EngineError>;
    async fn wait(&self, id: &ContainerId, timeout: Option<Duration>) -> Result<ExitOutcome, EngineError>;
    async fn list_containers(&self, sel: &Selector) -> Result<Vec<ContainerInfo>, EngineError>;
    async fn inspect(&self, id: &ContainerId) -> Result<ContainerPosture, EngineError>;
    async fn stats(&self, ids: &[ContainerId]) -> Result<Vec<ContainerStats>, EngineError>;
    async fn logs(&self, id: &ContainerId, q: &LogQuery) -> Result<Vec<LogLine>, EngineError>;

    // Networks
    async fn ensure_network(&self, spec: &NetworkSpec) -> Result<NetworkName, EngineError>;
    async fn connect(&self, id: &ContainerId, net: &NetworkName, aliases: &[DnsLabel]) -> Result<(), EngineError>;
    async fn list_networks(&self, sel: &Selector) -> Result<Vec<NetworkInfo>, EngineError>;
    async fn remove_network(&self, name: &NetworkName) -> Result<Removed, EngineError>;

    // Groups of containers that share limits
    async fn create_group(&self, spec: &GroupSpec) -> Result<(), EngineError>;
    async fn remove_group(&self, name: &GroupName) -> Result<Removed, EngineError>;

    // Volumes
    async fn ensure_volume(&self, spec: &VolumeSpec) -> Result<VolumeName, EngineError>;
    async fn list_volumes(&self, sel: &Selector) -> Result<Vec<VolumeInfo>, EngineError>;
    async fn remove_volume(&self, name: &VolumeName) -> Result<Removed, EngineError>;
}
```

Types (proposed, all engine-neutral):

- **Names.** `ContainerName`, `NetworkName`, `VolumeName`, `DnsLabel` are validated newtypes
  (`a-z0-9`, `-`, `_`, `.`, length-capped; `DnsLabel` ≤ 63, no `_`). The prefix helper
  `WorkspaceNames::new(slug)` gives `ws-<slug>` and `ws-<slug>-web`; it rejects a slug longer than
  53 characters, so the alias can never overflow.
- **Labels.** Every object Spillway creates carries `io.spillway.kind` (`workspace`, `agent`,
  `run`, `infra`), `io.spillway.environment`, and when relevant `io.spillway.project`,
  `io.spillway.workspace` (the slug), `io.spillway.run`. Labels are how Spillway finds its
  objects; names are the fallback for objects a project created without them (section 7.1).
- **`Selector`**: a conjunction of `label = value` and name rules (`prefix`, with an explicit
  list of separators). No free-form engine filter string crosses the trait.
- **`ContainerSpec`**: `name`, `image`, `argv` (never a shell string), `env` (explicit map,
  nothing inherited), `workdir`, `mounts[]` (`Bind { source, target, read_only }`,
  `Volume { name, target, read_only }`, `Tmpfs { target, size }`), `networks[]` with
  `aliases[]`, `labels`, `resources` (**required**: `cpus`, `memory_bytes`, `pids`; no
  "unlimited" value), `security` (defaults: `read_only_rootfs: true`, `cap_drop: All`,
  `cap_add: []` from a short allowlist, `no_new_privileges: true`, `user` inside the container),
  `stop_timeout`. There is deliberately **no** field for privileged mode, the environment's
  network or PID namespace, device access, or mounting an engine socket: the type cannot express
  them.
- **`ContainerInfo`**: `id`, `name`, `labels`, `state` (`created`, `running`, `exited`,
  `unknown`), `networks`, `created_at`.
- **`ContainerPosture`** (from `inspect`): `privileged`, `shares_environment_network`,
  `capabilities_added`, `read_only_rootfs`, `limits { cpus, memory_bytes, pids }` (each
  `Option`), `writable_binds[]`, `engine_socket_mounted`. Used to audit containers that a
  project command started (section 7.1).
- **`ContainerStats`**: `name`, `cpu_percent`, `mem_bytes`, `mem_limit_bytes`, `pids`: exactly
  the fields of `workspace.stats` in the `spillway-env` contract.
- **`LogQuery`**: `tail` (capped at 5000, the contract's max), `since`. **`LogLine`**:
  `container`, `time`, `text` (the contract's `workspace.logs` line).
- **`ExitOutcome`**: `Exited(code)`, `TimedOut`, `Killed`, `OomKilled`.
- **`Removed`**: `Removed` or `NotFound`. Every remove is idempotent: an object already gone is
  success, so `down` can be re-run after an interruption.
- **`EngineError`**: `Unavailable` (engine not reachable), `NotFound`, `Conflict`,
  `Unsupported(Capability)`, `InvalidSpec`, `Timeout`, `UntrustedOutput` (output that failed
  validation), `Runtime { message }`. `spillway-env` maps all of them to its contract code
  `runtime_error`, with the variant in `details`; no new contract code is needed. The contract's
  description of that code ("Git, Podman or proxy failure") becomes "Git, container engine or
  proxy failure" (wording only).

## 5. Capability discovery

`capabilities()` returns what the engine is and can do; the caller never guesses from `kind`.

```rust
pub struct Capabilities {
    pub kind: EngineKind,              // "podman"
    pub version: String,               // "5.4.2"
    pub api_version: Option<String>,
    pub rootless: bool,                // the engine runs without root privileges
    pub isolation: Isolation,          // UserNamespace | Rootful | Vm | ...
    pub cgroup_version: Option<u8>,    // 2
    pub limits: LimitSupport,          // cpu, memory, pids: enforced or not
    pub network_aliases: bool,         // DNS aliases on a named network
    pub labels: LabelSupport,          // containers, networks, volumes
    pub read_only_rootfs: bool,
    pub stats: bool,
    pub log_timestamps: bool,
    pub details: BTreeMap<String, String>, // engine-specific, display only (cgroup manager, network backend...)
}
```

Rules:

- `details` is for display and diagnostics only; no code outside the adapter branches on it.
- `check()` returns the `environment.check` entries owned by the engine: engine reachable,
  version supported, rootless (or its declared equivalent), limits enforced, edge network
  present. Each is `{id, ok, message}`, as in the contract (`environment.check`).
- A caller that needs a capability the engine lacks gets `Unsupported(capability)` before
  anything is created, never a half-made workspace.
- **Capability names** shared with the project definition (`container.requires`), engine-neutral
  and derived from the struct above: `rootless`, `cpu-limit`, `memory-limit`, `pids-limit`,
  `network-aliases`, `read-only-rootfs`, `stats`, `log-timestamps`. Adding a name is additive;
  an adapter that cannot detect a capability reports it as absent.
- Matching is a pure function `satisfies(&Capabilities, &[CapabilityName]) -> Result<(),
  Vec<CapabilityName>>`, unit-tested, used by `workspace.up` (refusal `capability_missing`
  naming what is missing) and by the overflow choice.
- Proposed additive field: `environment.info.engine` = `{kind, version, rootless}` (adding a field
  does not raise the contract), so the client and the scheduler can see it. To confirm.

## 6. The Podman adapter

The only module that knows Podman. Implementation (decided 2026-12-21): the `podman` CLI with JSON output
(`--format json`), run as the agent account, argv only (no shell), with a time limit per call.
The alternative (the libpod REST API over the rootless user socket) is set aside: it needs a
socket service that grants full control of the engine; it stays possible later behind the trait.

| Trait | Podman today / in the adapter |
| --- | --- |
| `capabilities`, `check` | `podman version`, `podman info` (rootless, cgroup version and manager, network backend). Requires rootless and cgroup v2; Podman ≥ 5.1 (decided 2026-12-24: removing a restart policy needs it), else `check` fails, naming the version found and the minimum. `verify-podman.sh` still accepts 5.0. |
| `ensure_network("edge")` | `podman network exists` / `create`. On an environment set up by `traefik-setup.sh` the Quadlet `edge.network` already provides it; the adapter only checks it there. |
| `create` | `podman create` with `--name`, `--label`, `--network <n> --network-alias <a>`, `--cpus`, `--memory` and `--memory-swap` equal (no swap beyond the limit), `--pids-limit`, `--read-only`, `--cap-drop=all`, `--security-opt no-new-privileges`, `--security-opt seccomp=<file>` (the engine's own profile, with sockets of the families `AF_UNIX`, `AF_INET`, `AF_INET6` and `AF_NETLINK` only: `AF_VSOCK` would reach the host of a virtual machine; no container is created when that profile cannot be read), `--mount` (with `ro` where asked), `--tmpfs`, `--env` one per variable. Never `--privileged`, `--network host`, `--pid host`, `--device`, or a mount of the Podman socket. |
| `start`, `stop`, `remove`, `wait` | `podman start`, `stop -t`, `rm -f`, `wait` (with the timeout done by the adapter). OOM read from `inspect` (`State.OOMKilled`). |
| `create_group`, `remove_group` | A pod used for its control group only: `podman pod create --infra=false --share=none` with `--cpus`, `--memory` and `--memory-swap`; `create` puts a container in it with `--pod`. The containers keep their networks and namespaces. A pod has no limit on processes. When the ceiling is reached, `State.OOMKilled` of the container may stay `false` (seen on Podman 6.2). By default Podman puts `conmon`, which watches a container, in the pod's control group (`oci_conmon_linux.go`, unless `INVOCATION_ID` is set): the kernel then kills it first, and logs and state are lost. So these containers are created with `--cgroups=no-conmon`, which leaves it with the caller, and started through `systemd-run --user --scope`, so that it does not end with the caller's service or session. |
| `list_*` | `podman ps -a`, `network ls`, `volume ls` with `--filter label=...`; name rules applied by the adapter on the parsed result (not as a regex passed to Podman). |
| `inspect` | `podman inspect` → `ContainerPosture` (`HostConfig.Privileged`, `NetworkMode`, `CapAdd`, `ReadonlyRootfs`, `Memory`, `NanoCpus`, `PidsLimit`, mounts). |
| `stats` | `podman stats --no-stream --format json`; percentages and sizes parsed into numbers. |
| `logs` | `podman logs --timestamps --tail <n>`; one `LogLine` per line, per container. |
| Workspace alias | The project's web entry point is attached to `edge` with the alias `ws-<slug>-web`; the route points at `http://ws-<slug>-web:80`. When Spillway itself attaches a container, `connect` with that alias. |

Podman-only notions (Quadlet, `systemd --user`, `podman system migrate`, pasta, subordinate ID
ranges, `podman secret`) stay in the adapter or in setup; no type of section 4 mentions them.

## 7. Who uses the trait

### 7.1 `spillway-env` (workspaces)

- **`workspace.up`.** `spillway-env` checks the engine (`capabilities`), ensures the edge
  network, then runs the project's declared `workspace.up` command with the contract's variables
  (`SPILLWAY_WORKSPACE_NAME=ws-<slug>`, `SPILLWAY_EDGE_NETWORK`...). After it, it lists the
  containers to audit (next item) and `inspect`s each: a container that breaks
  the baseline of section 9 (privileged, environment network, engine socket, no limit,
  restart policy) is
  reported in the workspace `error` with its reason, and fails the `up` (`posture_violation`,
  containers stopped; decision of 2026-12-21, section 11).
- **What the audit covers** (operator decision, 2026-12-22). Every container that bears the
  workspace's name (the name rules of `workspace.down` below) **whatever its labels**, plus every
  container labelled `io.spillway.workspace=<slug>`. A project sets the labels, so neither
  `io.spillway.kind=infra` nor another workspace's label exempts a container. Only the containers
  Spillway itself creates are exempt, identified by their fixed names, never by a label: the proxy
  is `traefik`, which is not a workspace name, so the rule above never reaches it. Audited
  containers are stopped on a violation, **never removed** on that basis: `down` keeps the
  narrower scope below (`Scope::audits` and `Scope::owns`).
- **Longer workspaces.** `up` also audits the containers whose names begin with the workspace's
  and are those of a longer known one (`demo-2` for `demo`). Each is judged with that workspace's
  mount rules (`MountRules::lend`), may not take a name or volume of the audited one, and is
  stopped only for what it breaks itself.
- **Names and mounts** (operator decision, 2026-12-23; criteria 10 and 11 of section 9). The
  names of a container are its own, its host name and its aliases on every network, compared
  without case. An audited container that answers to a name of another known workspace is a
  violation. `up` also inspects every other running container of `edge`: one that answers to a
  name of this workspace, or that belongs to no workspace and answers to a name of another one,
  is a violation and is stopped with the workspace's containers. One that cannot be inspected
  fails the `up` and is left running. Mounts are judged on the path given and on the path its
  links lead to (`posture::MountRules`, filled by `spillway-env`); a bind of a volume's folder
  is that volume. Every option of a volume that names a folder (`device`, and `lowerdir`,
  `upperdir`, `workdir` among its mount options) is judged as a mount; an option Spillway does
  not know only warns (`shared_mount`).
  **A container writes only inside its workspace** (operator decision, 2026-12-26): a writable
  mount whose source is not in the worktree (`MountRules::allow`), or a writable volume that no
  name or label gives to the workspace, is a violation. An anonymous volume is of the workspace
  whose container made it. A volume is another workspace's when its label or name says so, or, for an
  anonymous one (named by the engine, 64 hexadecimal digits), when a container of another
  workspace mounted it first (one created no later than the audited one: the creator keeps its
  volume although a refused borrower is still there). An owner that recreates its containers
  while a borrower's is left over is refused too, with that container named, until it is removed.
  **Read-only, shared mounts only warn** (`shared_mount`): the `.git` folder of the project's own
  clone (`MountRules::warn_only`), and a volume with a name that says no owner, mounted by another
  workspace's container. Writable, they warned too from 2026-12-23 to 2026-12-26. **A project that uses a refused mount or
  alias must adapt**: its next `up` fails.
- **What the project declares for its containers** (2026-12-22). Spillway never rewrites the
  containers a project command creates; it hands over values and checks the result. The command
  receives, whatever the project's stack, `SPILLWAY_CONTAINER_CPUS`, `SPILLWAY_CONTAINER_MEMORY`,
  `SPILLWAY_CONTAINER_PIDS` (settings `SPILLWAY_WORKSPACE_CONTAINER_*` of the environment, defaults 1,
  `512m`, 256; each replaced by the project's own value when its definition declares one in
  `[workspace.limits]`) and `SPILLWAY_CONTAINER_CAPABILITIES` (the allowlist, space-separated,
  without `CAP_`). The project must set on every container, one-off ones included: a CPU, a memory and a
  PIDs limit, all capabilities dropped but the allowed ones it needs, `no-new-privileges`; and must
  not publish a port, but those reserved for the workspace (criterion 5). It accepts that the workspace is
  stopped otherwise.
- **Missing limit or limit too high** (operator decision, 2026-12-22). The *applicable limit* is
  the project's value if declared, else the environment's. A container with no CPU, memory or PIDs
  limit is a violation. A container whose limit is above the applicable one is a **warning**: the
  report (`AuditReport::warnings`) and stderr name the container, the criterion, the value and the
  limit, and the workspace runs: `limit_exceeded: <container>: CPU limit 2 is above the applicable
  limit 1 (criterion 4)`. The project's limits are read before its command runs, so the command
  cannot change what it is checked against.
- **The Bash `spillway-env` applies the same audit** until the Rust one replaces it, **except
  criteria 10, 11 and 12**, which only the Rust one checks
  (`check_posture`; rules and wording of `posture::audit` and `posture::excesses`), also when the
  project command failed, and reports `posture_violation: <container>: <reason> (criterion <n>)`.
- **`workspace.list` / `show`.** `containers.running` and `containers.total` from
  `list_containers`.
- **`workspace.stats`.** `stats` on the workspace's containers; the result is the trait's
  `ContainerStats` as is.
- **`workspace.logs`.** `logs` per container, merged by time, capped by `tail`.
- **`workspace.down`** (task T7 of the handover). After the project's `workspace.down` command,
  `spillway-env` removes, in this order, **containers, then volumes, then networks** that belong
  to the workspace, and reports what it removed (event lines). An object belongs to the workspace
  when it has the label `io.spillway.workspace=<slug>`, **or** its name is `ws-<slug>` or starts
  with `ws-<slug>-` or `ws-<slug>_` (Compose's separator), **and it belongs to no other known
  workspace**. The separator alone is not enough: slugs may contain `-`, so `ws-demo-` also
  matches `ws-demo-2-web`, and cleaning `demo` would remove `demo-2`'s objects (error in the first
  version of this spec, found while implementing it, 2026-12-21). Therefore:
  1. the caller passes the list of all workspaces known on the environment, and the cleanup
     scope (`Scope::new`) refuses to build without it;
  2. a name that matches another known workspace's prefix with a longer slug (`ws-demo-2-...`
     when cleaning `demo`) is left alone;
  3. a label `io.spillway.workspace=<other>` always wins over the name: an object labelled for
     another workspace is never removed, whatever its name;
  4. a test covers each case (`tests/workspace_rules.rs`).
  The edge network and objects labelled
  `io.spillway.kind=infra` are never removed. A failed removal is reported and does not stop the
  others; re-running `down` finishes the job (removes are idempotent).
- **`environment.check`**: includes the engine's `check()` entries.
- **`environment.stats`** is **not** computed from the engine: it measures the whole environment
  (processes outside containers included) from the operating system. The engine's `stats` serves
  `workspace.stats` and the scheduler's per-container accounting only.

### 7.2 Containerised agents (separate card, reference only)

One container per agent, with only its workspace's worktree mounted (read-write) and, for a
group, the group's shared context mounted read-only. What this card needs from the trait:
`create` with bind mounts and `read_only`, labels `io.spillway.kind=agent`, resource limits,
its own network (not `edge`), and no engine socket inside. Everything else is that card's.

Built so far (`spillway_engine::agent`, `spillway_engine::gateway`): the plan, the start and the
removal of one agent. `agent.start` of `spillway-env` uses them for a project that asks for containers.

- **Objects.** Container and network `agent-<slug>`, and the gateway `agent-<slug>_gateway` (container
  and network), all labelled for the workspace, so `workspace.down` removes them and the audit covers
  the containers. What an earlier agent left is removed before a start.
- **Mounts.** The worktree at `/workspace` (read-write), its `.git` file read-only over it (Git on the
  environment follows that file; the folder it names is not mounted), the inputs of the agent (program,
  brief) read-only, `/tmp` and `HOME` in memory. A folder that is not a linked worktree is refused.
- **Image.** Pinned by digest, or refused; already on the environment: no registry is contacted. Its
  entry point is not used (`ContainerSpec::skip_entrypoint`).
- **Network.** The agent's network has no route to the outside and resolves no outside name. The gateway
  is on it as `gateway:3128`, and on a second network that has a route. It runs `spillway-env egress`
  with the operator's list of domain names. The agent starts only once the gateway listens.
- **What the gateway lets through.** `CONNECT <name>:443` for a listed name, nothing else (no plain HTTP,
  no address in place of a name). It resolves the name itself, once, refuses it if any of its addresses is
  not public (private, local, link-local, shared `100.64.0.0/10`, or one that embeds such an address) and
  connects to the addresses it checked. The TLS client must then name that same server, so an address
  shared by several sites does not open the others. Each refusal is a line of its log. Known limit:
  nothing is decrypted, so on a shared front end that ignores the TLS name, a request inside the
  connection can still ask for another site of that front end. Client hellos encrypted with ECH only show
  their public name, and are judged on it.
- **SELinux.** The Podman adapter relabels a bind source (`relabel=shared`) when the account owns it: a
  container could not read a home folder otherwise. What belongs to root is left as it is. Confinement
  is never turned off.
- **Logs.** The Podman adapter bounds the log of every container it creates (16 MB).

### 7.3 The application of an isolated workspace

`spillway_engine::application` creates the containers that a project with isolated agents declares
(`workspace.containers`, `spec-project-definition.md`). `workspace.up` uses it instead of the project's
command.

- **Objects.** `ws-<slug>_app` is the container that serves, `ws-<slug>_app_<name>` the others,
  `ws-<slug>-web` the front, `ws-<slug>_inside` their network and `ws-<slug>_data_<name>` the volumes. `_`
  is in no slug and no declared name, so none of them is the name of another workspace's object.
- **Network.** The project's containers are on `ws-<slug>_inside` only, which has no route to the outside,
  and know each other by their declared name. The front is on it and on `edge`. It runs `spillway-env
  forward`, which hands connections on port 8080 to the container that serves. No container of the
  project is ever on `edge`, so none reaches another workspace.
- **Mounts.** The worktree when it is declared, with its `.git` file read-only over it, volumes of the
  workspace, folders in memory. No other path of the environment can be named.
- **Posture.** Read-only root, no capability but those declared from the allowlist, the limits of the
  environment: what the project declares lowers them, and never raises them, because an agent may have
  written it. Images are pinned by digest and never pulled.
- **Ceiling.** The project's containers are in one group, `ws-<slug>_limits`, whose CPUs and memory are the
  environment's setting (`SPILLWAY_WORKSPACE_CPUS`, `SPILLWAY_WORKSPACE_MEMORY`): an agent chooses how many
  containers there are, not what they use together. The front is not in it. Processes are limited per
  container only.
- **Again.** `up` replaces the containers and the network and keeps the volumes. It is refused (`busy`)
  while an agent works in the workspace. The posture audit runs afterwards, as for any workspace.

### 7.4 The tests of a workstation without a runner

Decided on 2026-12-28 by the project coordinator, reversible, not yet confirmed by the operator:
`workspace.tests-start` runs the declared tests in a container when the environment is a workstation, names no
runner and has no `runq-remote`. A runner always comes first. The runs of the rules stay on a runner.

- **Same plan as an agent** (section 7.2: gateway, no route, read-only root, no capability, limits, pinned
  image never pulled), with `Purpose::Tests`. Objects `tests-<slug>` and `tests-<slug>_gateway`, labelled
  `io.spillway.kind=run` and `io.spillway.run=<slug>`, not for the workspace: the audit of its application would
  refuse a checkout that is not its worktree. `workspace.down` removes them by itself, after
  it ended the run and its supervisor, one that waits for its turn included.
- **A checkout of the tested commit**, detached, in the folder of the run and removed with it: what an agent
  left uncommitted, a `.env` or a key is not in it. `HOME` is a folder of the run, not memory: the cache of a
  package manager does not fit there.
- **No secret**: `runs.env` and `runs.env_template` of the base branch only. The template replaces a `.env`
  of the commit, and is never written through a link.
- **One at a time** for the machine: a lock held for the whole run, `running` meanwhile.
- **Approval** as on a runner, checked on the files of the checkout just before each command.
- **Known limits**: the output is read at the end of each command; `git` does not work inside; an
  end-to-end test starts its application itself.

### 7.5 Runner runs (reference: runq, not specified yet)

A run executes a project's declared command in a container: `ensure_image` (image declared by the
project), `create` with the checked-out commit mounted, a scratch volume or tmpfs for writes,
limits derived from the runner's settings (`SPILLWAY_MAX_RUNS` runs at a time), labels
`io.spillway.kind=run`, `io.spillway.run=<id>`; then `start`, `wait` with the run's timeout,
`logs`, `remove` (container and its scratch volume). `ExitOutcome` gives runq what it needs to
report a run (exit code, timeout, cancellation, OOM kill); the run states and codes themselves
belong to the runq spec when it is written. Running runs in containers through this trait is
runq's work, not this spec's.

## 8. Where the code lives

**Decided 2026-12-21 (operator):** a single `spillway-engine` crate (option 1): the trait, its
types, `FakeEngine` behind a `testing` feature, the Podman adapter behind a `podman` feature,
and the conformance suite. Only the binaries that drive containers depend on it; `spillway`
and `spillway-log` do not. The options are kept for the record.

1. **A `spillway-engine` crate**: trait, types, `FakeEngine` (behind a `testing` feature), and
   the Podman adapter as a module behind a `podman` feature. One place to read; adapters share
   the conformance suite. Grows with each engine.
2. **`spillway-engine` for the trait + one crate per adapter** (`spillway-engine-podman`...):
   strongest guarantee that nothing Podman-specific leaks (it does not compile into the trait
   crate); more crates to version.
3. **A module of `spillway-common`**: simplest while only `spillway-env` uses it; the engine's
   dependencies (process handling, JSON parsing) land in every binary that uses
   `spillway-common`, including the client, which never runs containers.

Whatever the choice: the binaries depend on the trait, and only the code that builds the engine
from the configuration names `PodmanEngine`.

## 9. Security: acceptance criteria for every adapter

Each criterion is a test of the conformance suite (section 10), run against every adapter.

1. **Rootless or equivalent.** Root inside a container is not root on the environment
   (user namespace or equivalent); `capabilities().rootless` is true, or the adapter documents
   and tests its equivalent isolation. An engine that needs root on the environment is refused by
   `check()`.
2. **No exposed engine socket.** No container created through the trait sees the engine's
   socket or API; the proxy reads routes from files. `inspect` reports a socket mount as a
   violation for containers created by project commands.
3. **No privileged container**, no added capability outside the allowlist, `no_new_privileges`
   on. The allowlist (operator decision, 2026-12-22): CHOWN, DAC_OVERRIDE, FOWNER, KILL,
   NET_BIND_SERVICE, SETGID, SETUID (`AddedCapability` in the engine crate; the Bash copy is
   compared with it by a test).
4. **Limits always.** CPU, memory (no swap beyond it) and PIDs are set on every container
   created through the trait, and **enforced** (the end-to-end tests check the kernel values and
   an OOM kill, as `verify-podman.sh` does). On a container that a project command created, a
   missing limit is a violation; a limit above the applicable one is a warning (section 7.1).
5. **No environment network namespace** (no `--network host` or equivalent), no published port
   except the proxy's, which setup owns, and the ports reserved for the workspace by
   `workspace.env_file` (operator decision, 2026-12-28): its containers may publish them on
   `127.0.0.1` only (`MountRules::allow_ports`). Refused: no address, any other address (`::1`
   included), a port the engine chooses, the port of another workspace, and every port where nothing is
   reserved, as in the runs. Accepted cost: any program of the environment can reach such a port,
   the agents of other workspaces included.
6. **Read-only where possible**: read-only root filesystem by default; read-only mounts for
   everything a container only reads (group shared context, a run's checked-out commit when the
   run does not write into it).
7. **Declared project commands run in containers, except workspace commands** (decision
   2026-12-11, amended 2026-12-21): test commands and runs never execute a project's code on the
   environment itself. `workspace.up` and `workspace.down` drive the engine, so they run on the
   environment under the agent account, after the first human validation; the containers they
   create are still audited against this section (posture check after `up`). A violation fails
   the workspace (`posture_violation`) and stops its containers; it is never a mere warning
   (operator decision, 2026-12-21). A limit that exists but is too high is not a violation
   (criterion 4).
8. **Engine output is untrusted.** Containers run project code, so names, labels, log lines and
   stats are attacker-controllable. The adapter: parses JSON with size limits and a strict schema
   (unknown fields ignored, wrong types → `UntrustedOutput`); never passes engine output to a
   shell or back into an argv without validating it as a name type; strips control characters and
   caps the length of log lines; ignores listed objects that do not match the selector they were
   asked for; never panics on bad output.
9. **No secrets in specs**: environment variables and mounts are explicit; nothing of the
   `spillway-env` process environment is inherited by a container.
10. **No name of another workspace** (operator decision, 2026-12-23): no container takes the
    network name or alias of another workspace (section 7.1).
11. **No mount of what protects the environment or belongs to others** (operator decision,
    2026-12-23), read-only mounts included: `~/.ssh`, anything under `/run`, a Spillway folder,
    the engine's storage, the volume of another workspace. Excepted: the workspace's worktree,
    and its group's shared context, read-only. The clone's `.git` folder and volumes shared
    between workspaces only warn (section 7.1).
12. **No restart policy** (operator decision, 2026-12-24): a container created by a project
    command has no restart policy. It is a violation like the others (criterion 7). The observed
    posture says whether the engine would restart the container; only the adapter knows how the
    engine says it (Podman: `HostConfig.RestartPolicy`, where only `no` means none; a missing or
    unreadable value fails the inspection, an unknown one counts as a policy). Stopping is not
    enough, because an engine may start a stopped container again (`podman-restart.service` does
    at boot for `always`): before the stop, `disable_restart` takes the policy away, also from a
    container that cannot be inspected. The container is kept. If the policy cannot be removed
    (`podman update --restart` needs Podman 5.1, the minimum of the engine check), the error says so
    (`AuditReport::restart_failures`). Containers Spillway creates have none; the proxy's unit is
    not concerned.

## 10. Tests expected

- **Unit, with `FakeEngine`** (a trait double, in memory): records calls, holds containers,
  networks and volumes, can inject errors and malformed output. Covers `workspace.down` cleanup
  (label and name rules, `_` separator, edge never removed, prefix not over-matching, re-run after
  a partial failure), `workspace.stats` / `logs` shaping, `Unsupported` before any creation,
  posture audit after `up`, run outcomes (`ExitOutcome`: exit code, timeout, cancellation, OOM). No engine needed.
- **Adapter parsing**, without Podman: recorded JSON outputs of the supported Podman versions as
  fixtures (stats, inspect, ps, info), including hostile cases (huge lines, control characters,
  unexpected names).
- **Conformance suite**: one set of tests written against the trait, run on `FakeEngine` in CI
  and on each real adapter end-to-end.
- **End-to-end with Podman on a throwaway environment**, ignored by default and enabled by a
  variable (e.g. `SPILLWAY_E2E_ENGINE=podman`): create, start, alias resolution on a network,
  limits enforced (`cpu.max`, `pids.max`, OOM kill), logs, stats, `wait` timeout, full workspace
  cleanup. Objects carry a dedicated test label and are removed by the test; never run against
  an environment with live workspaces.

## 11. Open questions (listed, not decided)

1. **Closed (2026-12-21):** engine per environment, compatibility by required capabilities
   (section 1, section 5). Still to confirm: the initial list of capability names.
2. **Closed (2026-12-21):** the abstraction lives in a `spillway-engine` crate (section 8).
3. **Closed (2026-12-21):** the Podman adapter drives the `podman` CLI with JSON output, as the
   scripts do; no socket service. The libpod API stays possible later behind the same trait.
4. **Closed (2026-12-21):** workspace commands run outside containers, on the environment,
   after the first human validation (criterion 7). Runs stay in containers.
5. **Closed (2026-12-21):** a posture violation after `up` fails the workspace with a dedicated
   additive code (`posture_violation`) naming the container and the broken criterion; the
   workspace's containers are stopped.
6. **Engines without a named network with aliases** (Kubernetes: services and ingress): whether
   the edge network and `ws-<slug>-web` stay part of the trait or become an adapter-level
   "expose workspace" operation.
7. **Image policy** for runs and agents: where pulls are allowed. Closed for the rest: the project
   declares them (`runs.image`, `agents.image`), pinned by digest only (2026-12-24, 2026-12-26).
8. **Orphan sweep**: whether `spillway-env` offers an operator command to list and remove
   engine objects that no stored workspace owns (the orphaned volumes of section 3), beside
   `route.remove`.
9. **Closed (2026-12-22):** a project may declare its own limits, above or below the
   `SPILLWAY_WORKSPACE_CONTAINER_*` values, for its workspace containers only; exceeding the applicable limit
   is a warning (section 7.1). Environment quotas stay per environment, with no quota per project.
10. **Engine-wide defaults (`containers.conf` of the agent account)**: `default_capabilities` could
    remove the capabilities outside the allowlist from every container that does not say
    otherwise. Not done, because: it also applies to image builds and to containers that are not
    workspaces; it has no key for a CPU limit or for `no-new-privileges`, so projects must
    declare those anyway; and a variable such as `CONTAINERS_CONF_OVERRIDE` given to the project
    command does not reach containers created through the engine's API service (Compose).
