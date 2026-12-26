//! `FakeEngine`: containers, networks and volumes in memory. It records calls and can be told
//! to fail or to return hostile output.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_trait::async_trait;

use crate::{
    clean_text, satisfies, Capabilities, ContainerEngine, ContainerId, ContainerInfo,
    ContainerName, ContainerPosture, ContainerSpec, ContainerState, ContainerStats, DnsLabel,
    EngineCheck, EngineError, EngineKind, ExitOutcome, GroupName, GroupSpec, ImageId, ImageRef,
    Isolation, LabelSupport, LimitSupport, LogLine, LogQuery, Mount, NetworkInfo, NetworkName,
    NetworkSpec, ObservedLimits, ObservedMount, PullPolicy, RemoveOpts, Removed, Selector,
    Timestamp, VolumeInfo, VolumeName, VolumeSpec, MAX_LOG_LINE_CHARS,
};

pub const FAKE_KIND: EngineKind = EngineKind::new("fake");

/// Operations of the trait, for call records and injected failures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Capabilities,
    Check,
    EnsureImage,
    Create,
    Start,
    Stop,
    DisableRestart,
    Remove,
    Wait,
    ListContainers,
    Inspect,
    Stats,
    Logs,
    EnsureNetwork,
    Connect,
    ListNetworks,
    RemoveNetwork,
    EnsureVolume,
    ListVolumes,
    RemoveVolume,
    CreateGroup,
    RemoveGroup,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeCall {
    pub op: Op,
    /// Name of the object, empty for operations without one.
    pub target: String,
}

/// What a fake container does once started, carried by its `argv`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FakeProgram {
    RunForever,
    Exit(i32),
    /// Print lines, then exit 0.
    Print(Vec<String>),
    PrintEnv,
    PrintLimits,
    PrintPrivileges,
    PrintUidMap,
    /// Exceed the memory limit.
    Exhaust,
    /// Exit 0 if the path is writable, 1 otherwise.
    Write(String),
    /// Exit 0 if the alias resolves on one of the container's networks, 1 otherwise.
    Resolve(String),
}

impl FakeProgram {
    pub fn argv(&self) -> Vec<String> {
        let (name, args) = match self {
            Self::RunForever => ("run-forever", vec![]),
            Self::Exit(code) => ("exit", vec![code.to_string()]),
            Self::Print(lines) => ("print", lines.clone()),
            Self::PrintEnv => ("print-env", vec![]),
            Self::PrintLimits => ("print-limits", vec![]),
            Self::PrintPrivileges => ("print-privileges", vec![]),
            Self::PrintUidMap => ("print-uid-map", vec![]),
            Self::Exhaust => ("exhaust", vec![]),
            Self::Write(path) => ("write", vec![path.clone()]),
            Self::Resolve(alias) => ("resolve", vec![alias.clone()]),
        };
        [vec!["fake".to_string(), name.to_string()], args].concat()
    }

    fn parse(argv: &[String]) -> Option<Self> {
        let [first, name, args @ ..] = argv else {
            return None;
        };
        if first != "fake" {
            return None;
        }
        Some(match (name.as_str(), args) {
            ("run-forever", []) => Self::RunForever,
            ("exit", [code]) => Self::Exit(code.parse().ok()?),
            ("print", lines) => Self::Print(lines.to_vec()),
            ("print-env", []) => Self::PrintEnv,
            ("print-limits", []) => Self::PrintLimits,
            ("print-privileges", []) => Self::PrintPrivileges,
            ("print-uid-map", []) => Self::PrintUidMap,
            ("exhaust", []) => Self::Exhaust,
            ("write", [path]) => Self::Write(path.clone()),
            ("resolve", [alias]) => Self::Resolve(alias.clone()),
            _ => return None,
        })
    }
}

/// A container a project command would have started, outside the trait.
#[derive(Debug, Clone)]
pub struct FakeContainer {
    pub name: String,
    pub labels: BTreeMap<String, String>,
    pub posture: ContainerPosture,
    pub state: ContainerState,
    pub networks: Vec<String>,
    pub volumes: Vec<String>,
    /// Raw lines, cleaned when read like those of a real engine.
    pub log: Vec<(Timestamp, String)>,
}

impl FakeContainer {
    pub fn running(name: &str, posture: ContainerPosture) -> Self {
        Self {
            name: name.to_string(),
            labels: BTreeMap::new(),
            posture,
            state: ContainerState::Running,
            networks: Vec::new(),
            volumes: Vec::new(),
            log: Vec::new(),
        }
    }
}

struct Entry {
    id: ContainerId,
    name: ContainerName,
    container: FakeContainer,
    created_at: Timestamp,
    /// `None` for containers added outside the trait.
    spec: Option<ContainerSpec>,
    aliases: BTreeMap<String, Vec<String>>,
    outcome: Option<ExitOutcome>,
}

struct State {
    capabilities: Capabilities,
    present_images: BTreeSet<String>,
    remote_images: BTreeSet<String>,
    containers: Vec<Entry>,
    networks: BTreeMap<NetworkName, BTreeMap<String, String>>,
    volumes: BTreeMap<VolumeName, BTreeMap<String, String>>,
    groups: BTreeMap<GroupName, GroupSpec>,
    rogue_containers: Vec<ContainerInfo>,
    failures: VecDeque<(Op, Option<String>, EngineError)>,
    says: Vec<(String, String)>,
    calls: Vec<FakeCall>,
    clock: i64,
    next_id: u64,
}

pub struct FakeEngine {
    edge: NetworkName,
    state: Mutex<State>,
}

impl FakeEngine {
    /// An engine with every capability, no image and no object.
    pub fn new(edge: NetworkName) -> Self {
        let capabilities = Capabilities {
            kind: FAKE_KIND,
            version: "1.0.0".into(),
            api_version: None,
            rootless: true,
            isolation: Isolation::UserNamespace,
            cgroup_version: Some(2),
            limits: LimitSupport {
                cpu: true,
                memory: true,
                pids: true,
            },
            network_aliases: true,
            labels: LabelSupport {
                containers: true,
                networks: true,
                volumes: true,
            },
            read_only_rootfs: true,
            stats: true,
            log_timestamps: true,
            details: BTreeMap::new(),
        };
        Self {
            edge,
            state: Mutex::new(State {
                capabilities,
                present_images: BTreeSet::new(),
                remote_images: BTreeSet::new(),
                containers: Vec::new(),
                networks: BTreeMap::new(),
                volumes: BTreeMap::new(),
                groups: BTreeMap::new(),
                rogue_containers: Vec::new(),
                says: Vec::new(),
                failures: VecDeque::new(),
                calls: Vec::new(),
                clock: 1_800_000_000,
                next_id: 1,
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn set_capabilities(&self, change: impl FnOnce(&mut Capabilities)) {
        change(&mut self.lock().capabilities);
    }

    /// An image already on the environment.
    pub fn add_image(&self, image: &ImageRef) {
        self.lock().present_images.insert(image.to_string());
    }

    /// An image that a pull would find.
    pub fn add_remote_image(&self, image: &ImageRef) {
        self.lock().remote_images.insert(image.to_string());
    }

    /// Add a container as a project command would, without the trait's checks.
    pub fn add_container(&self, container: FakeContainer) -> Result<ContainerId, EngineError> {
        let mut state = self.lock();
        let name = ContainerName::observed(container.name.as_str())?;
        state.insert(name, container, None, BTreeMap::new())
    }

    pub fn add_network(&self, name: &str, labels: &[(&str, &str)]) -> Result<(), EngineError> {
        let name = NetworkName::observed(name)?;
        self.lock().networks.insert(name, to_map(labels));
        Ok(())
    }

    pub fn add_volume(&self, name: &str, labels: &[(&str, &str)]) -> Result<(), EngineError> {
        let name = VolumeName::observed(name)?;
        self.lock().volumes.insert(name, to_map(labels));
        Ok(())
    }

    /// The next `op` (on `target`, if given) fails once with `error`. Use
    /// [`EngineError::UntrustedOutput`] for malformed output.
    pub fn fail_next(&self, op: Op, target: Option<&str>, error: EngineError) {
        self.lock()
            .failures
            .push_back((op, target.map(str::to_string), error));
    }

    /// The containers of this name, already there or not, print this line.
    pub fn say(&self, name: &str, line: &str) {
        self.lock().says.push((name.into(), line.into()));
    }

    /// From now on, list this container whatever the selector: an engine whose filter lies.
    pub fn list_rogue_container(&self, info: ContainerInfo) {
        self.lock().rogue_containers.push(info);
    }

    /// What the engine does by itself, after an exit or a reboot of the environment: start every
    /// container that has a restart policy, a stopped one included.
    pub fn apply_restart_policies(&self) {
        let mut state = self.lock();
        for entry in &mut state.containers {
            if entry.container.posture.restarts {
                entry.container.state = ContainerState::Running;
                entry.outcome = None;
            }
        }
    }

    pub fn calls(&self) -> Vec<FakeCall> {
        self.lock().calls.clone()
    }

    /// The groups that exist.
    pub fn groups(&self) -> Vec<GroupSpec> {
        self.lock().groups.values().cloned().collect()
    }

    /// Names of every object, sorted: containers, networks, volumes.
    pub fn objects(&self) -> (Vec<String>, Vec<String>, Vec<String>) {
        let state = self.lock();
        let mut containers: Vec<_> = state
            .containers
            .iter()
            .map(|c| c.name.to_string())
            .collect();
        containers.sort_unstable();
        (
            containers,
            state.networks.keys().map(ToString::to_string).collect(),
            state.volumes.keys().map(ToString::to_string).collect(),
        )
    }

    /// Record the call, then fail if a failure was injected.
    fn enter(&self, op: Op, target: &str) -> Result<MutexGuard<'_, State>, EngineError> {
        let mut state = self.lock();
        state.calls.push(FakeCall {
            op,
            target: target.to_string(),
        });
        let hit = state
            .failures
            .iter()
            .position(|(o, t, _)| *o == op && t.as_deref().is_none_or(|t| t == target));
        match hit.and_then(|at| state.failures.remove(at)) {
            Some((_, _, error)) => Err(error),
            None => Ok(state),
        }
    }

    /// Same, for an operation on a container: the record carries its name.
    fn enter_container(
        &self,
        op: Op,
        id: &ContainerId,
    ) -> Result<(MutexGuard<'_, State>, usize), EngineError> {
        let name = {
            let state = self.lock();
            let found = state.containers.iter().find(|c| c.id == *id);
            found.map_or_else(|| id.to_string(), |c| c.name.to_string())
        };
        let state = self.enter(op, &name)?;
        match state.containers.iter().position(|c| c.id == *id) {
            Some(at) => Ok((state, at)),
            None => Err(EngineError::NotFound(format!("container {id}"))),
        }
    }
}

fn to_map(labels: &[(&str, &str)]) -> BTreeMap<String, String> {
    labels
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn runtime(message: &str) -> EngineError {
    EngineError::Runtime {
        message: message.to_string(),
    }
}

impl State {
    fn tick(&mut self) -> Timestamp {
        self.clock += 1;
        Timestamp::from_unix(self.clock).expect("the fake clock stays in range")
    }

    fn insert(
        &mut self,
        name: ContainerName,
        container: FakeContainer,
        spec: Option<ContainerSpec>,
        aliases: BTreeMap<String, Vec<String>>,
    ) -> Result<ContainerId, EngineError> {
        if self.containers.iter().any(|c| c.name == name) {
            return Err(EngineError::Conflict(format!("container {name} exists")));
        }
        let id = ContainerId::new(format!("{:064x}", self.next_id))?;
        self.next_id += 1;
        let created_at = self.tick();
        self.containers.push(Entry {
            id: id.clone(),
            name,
            container,
            created_at,
            spec,
            aliases,
            outcome: None,
        });
        Ok(id)
    }

    /// Run the program of a container that has just started.
    fn execute(&mut self, at: usize) {
        let Some(spec) = self.containers[at].spec.clone() else {
            return;
        };
        let program = FakeProgram::parse(&spec.argv).unwrap_or(FakeProgram::RunForever);
        let (lines, outcome) = match program {
            FakeProgram::RunForever => (vec![], None),
            FakeProgram::Exit(code) => (vec![], Some(ExitOutcome::Exited(code))),
            FakeProgram::Print(lines) => (lines, Some(ExitOutcome::Exited(0))),
            FakeProgram::PrintEnv => (
                spec.env.iter().map(|(k, v)| format!("{k}={v}")).collect(),
                Some(ExitOutcome::Exited(0)),
            ),
            FakeProgram::PrintLimits => (
                vec![
                    format!("cpu {:.0} 100000", spec.resources.cpus() * 100_000.0),
                    format!("memory {}", spec.resources.memory_bytes()),
                    "swap 0".to_string(),
                    format!("pids {}", spec.resources.pids()),
                ],
                Some(ExitOutcome::Exited(0)),
            ),
            FakeProgram::PrintPrivileges => (
                vec!["CapEff: 0000000000000000".into(), "NoNewPrivs: 1".into()],
                Some(ExitOutcome::Exited(0)),
            ),
            FakeProgram::PrintUidMap => (
                vec!["0 1000 1".to_string(), "1 100000 65536".to_string()],
                Some(ExitOutcome::Exited(0)),
            ),
            FakeProgram::Exhaust => (vec![], Some(ExitOutcome::OomKilled)),
            FakeProgram::Write(path) => {
                let code = i32::from(!writable(&spec, &path));
                (vec![], Some(ExitOutcome::Exited(code)))
            }
            FakeProgram::Resolve(alias) => {
                let own = &self.containers[at].container.networks;
                let found = self.containers.iter().any(|c| {
                    c.container.state == ContainerState::Running
                        && own
                            .iter()
                            .any(|n| c.aliases.get(n).is_some_and(|a| a.contains(&alias)))
                });
                (vec![], Some(ExitOutcome::Exited(i32::from(!found))))
            }
        };
        for line in lines {
            let time = self.tick();
            self.containers[at].container.log.push((time, line));
        }
        if outcome.is_some() {
            self.containers[at].container.state = ContainerState::Exited;
            self.containers[at].outcome = outcome;
        }
    }
}

/// Whether the deepest mount holding `path`, or the root filesystem, is writable.
fn writable(spec: &ContainerSpec, path: &str) -> bool {
    let mut best = (0, !spec.security.read_only_rootfs);
    for mount in &spec.mounts {
        let (target, open) = match mount {
            Mount::Bind {
                target, read_only, ..
            }
            | Mount::Volume {
                target, read_only, ..
            } => (target, !read_only),
            Mount::Tmpfs { target, .. } => (target, true),
        };
        if std::path::Path::new(path).starts_with(target) && target.len() > best.0 {
            best = (target.len(), open);
        }
    }
    best.1
}

fn posture_of(spec: &ContainerSpec) -> ContainerPosture {
    let caps: Vec<String> = spec
        .security
        .cap_add
        .iter()
        .map(|c| c.as_str().to_string())
        .collect();
    ContainerPosture {
        capabilities_added: caps.clone(),
        effective_capabilities: caps,
        no_new_privileges: true,
        read_only_rootfs: spec.security.read_only_rootfs,
        limits: ObservedLimits {
            cpus: Some(spec.resources.cpus()),
            memory_bytes: Some(spec.resources.memory_bytes()),
            pids: Some(u64::from(spec.resources.pids())),
        },
        mounts: spec
            .mounts
            .iter()
            .filter_map(|m| match m {
                Mount::Bind {
                    source, read_only, ..
                } => Some(ObservedMount::Path {
                    paths: vec![source.into()],
                    writable: !read_only,
                }),
                Mount::Volume {
                    name, read_only, ..
                } => Some(ObservedMount::Volume {
                    writable: !read_only,
                    unknown_options: Vec::new(),
                    name: name.to_string(),
                    labels: BTreeMap::new(),
                }),
                Mount::Tmpfs { .. } => None,
            })
            .collect(),
        network_names: spec
            .networks
            .iter()
            .flat_map(|n| n.aliases.iter().map(ToString::to_string))
            .collect(),
        writable_binds: spec
            .mounts
            .iter()
            .filter_map(|m| match m {
                Mount::Bind {
                    source,
                    read_only: false,
                    ..
                } => Some(source.clone()),
                _ => None,
            })
            .collect(),
        ..Default::default()
    }
}

#[async_trait]
impl ContainerEngine for FakeEngine {
    fn kind(&self) -> EngineKind {
        FAKE_KIND
    }

    async fn capabilities(&self) -> Result<Capabilities, EngineError> {
        Ok(self.enter(Op::Capabilities, "")?.capabilities.clone())
    }

    async fn check(&self) -> Result<Vec<EngineCheck>, EngineError> {
        let state = self.enter(Op::Check, "")?;
        let check = |id: &str, ok: bool| EngineCheck {
            id: id.to_string(),
            ok,
            message: if ok { "ok" } else { "missing" }.to_string(),
        };
        let limits = state.capabilities.limits;
        Ok(vec![
            check("engine-reachable", true),
            check("engine-version", true),
            check("engine-rootless", state.capabilities.rootless),
            check("engine-limits", limits.cpu && limits.memory && limits.pids),
            check("edge-network", state.networks.contains_key(&self.edge)),
        ])
    }

    async fn ensure_image(
        &self,
        image: &ImageRef,
        policy: PullPolicy,
    ) -> Result<ImageId, EngineError> {
        let mut state = self.enter(Op::EnsureImage, image.as_str())?;
        let present = state.present_images.contains(image.as_str());
        let remote = state.remote_images.contains(image.as_str());
        match policy {
            PullPolicy::Never | PullPolicy::Missing if present => {}
            PullPolicy::Missing | PullPolicy::Always if remote => {
                state.present_images.insert(image.to_string());
            }
            _ => return Err(EngineError::NotFound(format!("image {image}"))),
        }
        let sum: u64 = image.as_str().bytes().map(u64::from).sum();
        ImageId::new(format!("{sum:064x}"))
    }

    async fn create(&self, spec: &ContainerSpec) -> Result<ContainerId, EngineError> {
        let mut state = self.enter(Op::Create, spec.name.as_str())?;
        spec.validate()?;
        if let Err(missing) = satisfies(&state.capabilities, &spec.required_capabilities()) {
            return Err(EngineError::Unsupported(missing[0]));
        }
        if !state.present_images.contains(spec.image.as_str()) {
            return Err(EngineError::NotFound(format!("image {}", spec.image)));
        }
        if let Some(missing) = spec
            .networks
            .iter()
            .find(|n| !state.networks.contains_key(&n.network))
        {
            return Err(EngineError::NotFound(format!(
                "network {}",
                missing.network
            )));
        }
        if let Some(missing) = spec
            .group
            .as_ref()
            .filter(|g| !state.groups.contains_key(g))
        {
            return Err(EngineError::NotFound(format!("group {missing}")));
        }
        let volumes: Vec<_> = spec
            .mounts
            .iter()
            .filter_map(|m| match m {
                Mount::Volume { name, .. } => Some(name),
                _ => None,
            })
            .collect();
        if let Some(missing) = volumes.iter().find(|v| !state.volumes.contains_key(v)) {
            return Err(EngineError::NotFound(format!("volume {missing}")));
        }
        let container = FakeContainer {
            name: spec.name.to_string(),
            labels: spec.labels.as_map().clone(),
            posture: posture_of(spec),
            state: ContainerState::Created,
            networks: spec
                .networks
                .iter()
                .map(|n| n.network.to_string())
                .collect(),
            volumes: volumes.iter().map(ToString::to_string).collect(),
            log: Vec::new(),
        };
        let aliases = spec
            .networks
            .iter()
            .map(|n| {
                let aliases = n.aliases.iter().map(ToString::to_string).collect();
                (n.network.to_string(), aliases)
            })
            .collect();
        state.insert(spec.name.clone(), container, Some(spec.clone()), aliases)
    }

    async fn start(&self, id: &ContainerId) -> Result<(), EngineError> {
        let (mut state, at) = self.enter_container(Op::Start, id)?;
        if state.containers[at].container.state != ContainerState::Running {
            state.containers[at].container.state = ContainerState::Running;
            state.containers[at].outcome = None;
            state.execute(at);
        }
        Ok(())
    }

    async fn stop(&self, id: &ContainerId, _grace: Duration) -> Result<(), EngineError> {
        let (mut state, at) = self.enter_container(Op::Stop, id)?;
        let entry = &mut state.containers[at];
        if entry.container.state == ContainerState::Running {
            entry.container.state = ContainerState::Exited;
            entry.outcome = Some(ExitOutcome::Killed);
        }
        Ok(())
    }

    async fn disable_restart(&self, id: &ContainerId) -> Result<(), EngineError> {
        let (mut state, at) = self.enter_container(Op::DisableRestart, id)?;
        state.containers[at].container.posture.restarts = false;
        Ok(())
    }

    async fn remove(&self, id: &ContainerId, opts: RemoveOpts) -> Result<Removed, EngineError> {
        let (mut state, at) = match self.enter_container(Op::Remove, id) {
            Err(EngineError::NotFound(_)) => return Ok(Removed::NotFound),
            other => other?,
        };
        if state.containers[at].container.state == ContainerState::Running && !opts.force {
            return Err(EngineError::Conflict("the container is running".into()));
        }
        let joined =
            |c: &Entry| c.container.posture.joined_container.as_deref() == Some(id.as_str());
        if state.containers.iter().any(joined) {
            return Err(EngineError::Conflict(
                "other containers depend on it".into(),
            ));
        }
        state.containers.remove(at);
        Ok(Removed::Removed)
    }

    /// Never blocks: a container that still runs is a time-out.
    async fn wait(
        &self,
        id: &ContainerId,
        timeout: Option<Duration>,
    ) -> Result<ExitOutcome, EngineError> {
        let (state, at) = self.enter_container(Op::Wait, id)?;
        match (state.containers[at].outcome, timeout) {
            (Some(outcome), _) => Ok(outcome),
            (None, Some(_)) => Ok(ExitOutcome::TimedOut),
            (None, None) => Err(EngineError::Timeout("the fake would wait forever".into())),
        }
    }

    async fn list_containers(&self, sel: &Selector) -> Result<Vec<ContainerInfo>, EngineError> {
        let state = self.enter(Op::ListContainers, "")?;
        let mut list: Vec<_> = state
            .containers
            .iter()
            .filter(|c| sel.matches(c.name.as_str(), &c.container.labels))
            .map(|c| ContainerInfo {
                id: c.id.clone(),
                name: c.name.clone(),
                labels: c.container.labels.clone(),
                state: c.container.state,
                networks: c.container.networks.clone(),
                created_at: Some(c.created_at),
            })
            .collect();
        list.extend(state.rogue_containers.iter().cloned());
        Ok(list)
    }

    async fn inspect(&self, id: &ContainerId) -> Result<ContainerPosture, EngineError> {
        let (state, at) = self.enter_container(Op::Inspect, id)?;
        Ok(state.containers[at].container.posture.clone())
    }

    async fn stats(&self, ids: &[ContainerId]) -> Result<Vec<ContainerStats>, EngineError> {
        let state = self.enter(Op::Stats, "")?;
        ids.iter()
            .map(|id| {
                let entry = state
                    .containers
                    .iter()
                    .find(|c| c.id == *id)
                    .ok_or_else(|| EngineError::NotFound(format!("container {id}")))?;
                let running = entry.container.state == ContainerState::Running;
                let limit = entry.container.posture.limits.memory_bytes.unwrap_or(0);
                Ok(ContainerStats {
                    name: entry.name.clone(),
                    cpu_percent: if running { 1.5 } else { 0.0 },
                    mem_bytes: if running { limit / 2 } else { 0 },
                    mem_limit_bytes: if running { limit } else { 0 },
                    pids: u64::from(running),
                })
            })
            .collect()
    }

    async fn logs(&self, id: &ContainerId, query: &LogQuery) -> Result<Vec<LogLine>, EngineError> {
        let (state, at) = self.enter_container(Op::Logs, id)?;
        let entry = &state.containers[at];
        let mut lines: Vec<_> = entry
            .container
            .log
            .iter()
            .filter(|(time, _)| query.since.is_none_or(|since| *time >= since))
            .map(|(time, text)| LogLine {
                container: entry.name.clone(),
                time: *time,
                text: clean_text(text, MAX_LOG_LINE_CHARS),
            })
            .collect();
        let said = state.says.iter().filter(|(n, _)| n == entry.name.as_str());
        lines.extend(said.map(|(_, text)| LogLine {
            container: entry.name.clone(),
            time: entry.created_at,
            text: clean_text(text, MAX_LOG_LINE_CHARS),
        }));
        lines.sort_by_key(|line| line.time);
        let excess = lines.len().saturating_sub(query.lines());
        lines.drain(..excess);
        Ok(lines)
    }

    async fn ensure_network(&self, spec: &NetworkSpec) -> Result<NetworkName, EngineError> {
        let mut state = self.enter(Op::EnsureNetwork, spec.name.as_str())?;
        state
            .networks
            .entry(spec.name.clone())
            .or_insert_with(|| spec.labels.as_map().clone());
        Ok(spec.name.clone())
    }

    async fn connect(
        &self,
        id: &ContainerId,
        net: &NetworkName,
        aliases: &[DnsLabel],
    ) -> Result<(), EngineError> {
        let (mut state, at) = self.enter_container(Op::Connect, id)?;
        if !state.networks.contains_key(net) {
            return Err(EngineError::NotFound(format!("network {net}")));
        }
        let entry = &mut state.containers[at];
        if entry.container.networks.is_empty() {
            return Err(runtime("the container has no network to add to"));
        }
        if entry.container.networks.iter().any(|n| n == net.as_str()) {
            return Err(EngineError::Conflict("already connected".into()));
        }
        entry.container.networks.push(net.to_string());
        entry.aliases.insert(
            net.to_string(),
            aliases.iter().map(ToString::to_string).collect(),
        );
        Ok(())
    }

    async fn list_networks(&self, sel: &Selector) -> Result<Vec<NetworkInfo>, EngineError> {
        let state = self.enter(Op::ListNetworks, "")?;
        Ok(state
            .networks
            .iter()
            .filter(|(name, labels)| sel.matches(name.as_str(), labels))
            .map(|(name, labels)| NetworkInfo {
                name: name.clone(),
                labels: labels.clone(),
            })
            .collect())
    }

    async fn remove_network(&self, name: &NetworkName) -> Result<Removed, EngineError> {
        let mut state = self.enter(Op::RemoveNetwork, name.as_str())?;
        let used = |c: &Entry| c.container.networks.iter().any(|n| n == name.as_str());
        if state.containers.iter().any(used) {
            return Err(EngineError::Conflict("the network is in use".into()));
        }
        Ok(match state.networks.remove(name) {
            Some(_) => Removed::Removed,
            None => Removed::NotFound,
        })
    }

    async fn create_group(&self, spec: &GroupSpec) -> Result<(), EngineError> {
        let mut state = self.enter(Op::CreateGroup, spec.name.as_str())?;
        if state.groups.contains_key(&spec.name) {
            return Err(EngineError::Conflict("the group exists".into()));
        }
        state.groups.insert(spec.name.clone(), spec.clone());
        Ok(())
    }

    async fn remove_group(&self, name: &GroupName) -> Result<Removed, EngineError> {
        let mut state = self.enter(Op::RemoveGroup, name.as_str())?;
        let used = |c: &Entry| {
            c.spec
                .as_ref()
                .is_some_and(|s| s.group.as_ref() == Some(name))
        };
        if state.containers.iter().any(used) {
            return Err(EngineError::Conflict("the group is in use".into()));
        }
        Ok(match state.groups.remove(name) {
            Some(_) => Removed::Removed,
            None => Removed::NotFound,
        })
    }

    async fn ensure_volume(&self, spec: &VolumeSpec) -> Result<VolumeName, EngineError> {
        let mut state = self.enter(Op::EnsureVolume, spec.name.as_str())?;
        state
            .volumes
            .entry(spec.name.clone())
            .or_insert_with(|| spec.labels.as_map().clone());
        Ok(spec.name.clone())
    }

    async fn list_volumes(&self, sel: &Selector) -> Result<Vec<VolumeInfo>, EngineError> {
        let state = self.enter(Op::ListVolumes, "")?;
        Ok(state
            .volumes
            .iter()
            .filter(|(name, labels)| sel.matches(name.as_str(), labels))
            .map(|(name, labels)| VolumeInfo {
                name: name.clone(),
                labels: labels.clone(),
            })
            .collect())
    }

    async fn remove_volume(&self, name: &VolumeName) -> Result<Removed, EngineError> {
        let mut state = self.enter(Op::RemoveVolume, name.as_str())?;
        let used = |c: &Entry| c.container.volumes.iter().any(|v| v == name.as_str());
        if state.containers.iter().any(used) {
            return Err(EngineError::Conflict("the volume is in use".into()));
        }
        Ok(match state.volumes.remove(name) {
            Some(_) => Removed::Removed,
            None => Removed::NotFound,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_round_trip_through_argv() {
        for program in [
            FakeProgram::RunForever,
            FakeProgram::Exit(-3),
            FakeProgram::Print(vec!["a".into(), "b c".into()]),
            FakeProgram::Write("/x".into()),
            FakeProgram::Resolve("web".into()),
        ] {
            assert_eq!(FakeProgram::parse(&program.argv()), Some(program));
        }
        assert_eq!(FakeProgram::parse(&["sh".into(), "-c".into()]), None);
    }

    #[tokio::test]
    async fn an_injected_failure_happens_once_on_its_target() {
        let engine = FakeEngine::new(NetworkName::new("edge").unwrap());
        engine.add_volume("a", &[]).unwrap();
        engine.add_volume("b", &[]).unwrap();
        let error = EngineError::UntrustedOutput("bad".into());
        engine.fail_next(Op::RemoveVolume, Some("b"), error.clone());
        let (a, b) = (VolumeName::new("a").unwrap(), VolumeName::new("b").unwrap());
        assert_eq!(engine.remove_volume(&a).await, Ok(Removed::Removed));
        assert_eq!(engine.remove_volume(&b).await, Err(error));
        assert_eq!(engine.remove_volume(&b).await, Ok(Removed::Removed));
        assert_eq!(engine.calls().len(), 3);
        assert_eq!(engine.calls()[1].target, "b");
    }

    #[tokio::test]
    async fn pull_policies() {
        let engine = FakeEngine::new(NetworkName::new("edge").unwrap());
        let image = ImageRef::new("localhost/app").unwrap();
        for policy in [PullPolicy::Never, PullPolicy::Missing, PullPolicy::Always] {
            let err = engine.ensure_image(&image, policy).await.unwrap_err();
            assert_eq!(err.variant(), "not_found");
        }
        engine.add_remote_image(&image);
        assert!(engine
            .ensure_image(&image, PullPolicy::Never)
            .await
            .is_err());
        assert!(engine
            .ensure_image(&image, PullPolicy::Missing)
            .await
            .is_ok());
        assert!(engine.ensure_image(&image, PullPolicy::Never).await.is_ok());
    }
}
