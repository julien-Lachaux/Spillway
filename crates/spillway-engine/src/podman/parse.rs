//! Reading the CLI's answers. Containers run project code, so everything here may have been
//! written by an attacker: strict types, unknown fields ignored, no panic.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::Deserialize;

use super::{Facts, PODMAN_KIND};
use crate::{
    clean_text, Capabilities, ContainerId, ContainerInfo, ContainerName, ContainerPosture,
    ContainerState, ContainerStats, EngineError, ExitOutcome, ImageId, Isolation, LabelSupport,
    LimitSupport, LogLine, LogQuery, NetworkInfo, NetworkName, ObservedLimits, ObservedMount,
    PublishedPort, Selector, Timestamp, VolumeInfo, VolumeName, MAX_LOG_LINE_CHARS,
};

/// Longest engine-provided text kept in an error or a detail.
const MAX_TEXT: usize = 500;

fn untrusted(what: &str) -> EngineError {
    EngineError::UntrustedOutput(what.to_string())
}

fn json<T: DeserializeOwned>(what: &str, bytes: &[u8]) -> Result<T, EngineError> {
    // The position is enough to investigate; the content is not echoed.
    serde_json::from_slice(bytes).map_err(|e| {
        untrusted(&format!(
            "{what}: unexpected JSON at line {}, column {}",
            e.line(),
            e.column()
        ))
    })
}

type LabelMap = BTreeMap<String, String>;

/// Labels for display and matching by the caller: cleaned, and capped in length.
fn clean_labels(labels: LabelMap) -> LabelMap {
    labels
        .into_iter()
        .map(|(k, v)| (clean_text(&k, 1024), clean_text(&v, 4096)))
        .collect()
}

/// `systemd-run` failed before it ran the CLI, whose own errors start with `Error:`.
pub(super) fn no_scope(stderr: &str) -> Option<EngineError> {
    let line = stderr
        .lines()
        .map(str::trim_start)
        .find(|l| l.starts_with("Failed to ") || l.starts_with("Error:"))?;
    let why = line.strip_prefix("Failed to ")?;
    Some(EngineError::Unavailable(format!(
        "the systemd session of this account does not answer (failed to {}): log in as this \
         account, or keep its session with `loginctl enable-linger`",
        clean_text(why.trim(), MAX_TEXT)
    )))
}

/// Turn the CLI's error output into an [`EngineError`]. Only the last `Error:` line counts:
/// warnings may come before it.
pub(super) fn error(stderr: &str) -> EngineError {
    let line = stderr
        .lines()
        .rev()
        .find_map(|l| l.trim_start().strip_prefix("Error:"))
        .or_else(|| stderr.lines().rev().find(|l| !l.trim().is_empty()))
        .unwrap_or("no message");
    let message = clean_text(line.trim(), MAX_TEXT);
    let says = |needles: &[&str]| needles.iter().any(|n| message.contains(n));
    if says(&[
        "no such container",
        "no such volume",
        "no such network",
        "no such pod",
        "network not found",
        "image not known",
        "no such image",
    ]) {
        EngineError::NotFound(message)
    } else if says(&[
        "already in use",
        "already exists",
        "already used",
        "is being used",
        "already connected",
        "as it is running",
        "container state improper",
        "has dependent containers",
    ]) {
        EngineError::Conflict(message)
    } else {
        EngineError::Runtime { message }
    }
}

// --- Discovery -------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct VersionAnswer {
    client: ClientVersion,
}

#[derive(Deserialize)]
struct ClientVersion {
    #[serde(rename = "Version")]
    version: String,
    #[serde(rename = "APIVersion")]
    api_version: Option<String>,
}

#[derive(Deserialize)]
struct InfoAnswer {
    host: HostInfo,
    #[serde(default)]
    store: StoreInfo,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HostInfo {
    security: SecurityInfo,
    cgroup_version: String,
    #[serde(default)]
    cgroup_manager: String,
    #[serde(default)]
    cgroup_controllers: Option<Vec<String>>,
    #[serde(default)]
    network_backend: String,
    #[serde(default)]
    network_backend_info: Option<NetworkBackendInfo>,
    #[serde(default)]
    remote_socket: Option<RemoteSocket>,
    #[serde(default)]
    rootless_network_cmd: String,
    #[serde(default)]
    service_is_remote: bool,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct StoreInfo {
    #[serde(default)]
    graph_root: String,
    #[serde(default)]
    volume_path: String,
}

/// Where the engine keeps what it stores: images and layers, and the volumes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Storage {
    graph_root: Option<PathBuf>,
    volume_path: Option<PathBuf>,
}

impl Storage {
    fn new(info: StoreInfo) -> Self {
        let folder = |text: String| Some(PathBuf::from(text)).filter(|p| p.is_absolute());
        Self {
            graph_root: folder(info.graph_root),
            volume_path: folder(info.volume_path),
        }
    }

    /// The volume whose folder `path` is, or is inside.
    fn volume_of(&self, path: &Path) -> Option<String> {
        let inside = path.strip_prefix(self.volume_path.as_deref()?).ok()?;
        inside
            .components()
            .next()?
            .as_os_str()
            .to_str()
            .map(str::to_string)
    }

    /// Whether `path` is, holds or is part of the engine's storage.
    fn touches(&self, path: &Path) -> bool {
        [&self.graph_root, &self.volume_path]
            .into_iter()
            .flatten()
            .any(|folder| path.starts_with(folder) || folder.starts_with(path))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SecurityInfo {
    rootless: bool,
    #[serde(default)]
    seccomp_enabled: bool,
    #[serde(default)]
    seccomp_profile_path: String,
}

#[derive(Deserialize)]
struct NetworkBackendInfo {
    #[serde(default)]
    dns: Option<DnsInfo>,
}

#[derive(Deserialize)]
struct DnsInfo {
    #[serde(default)]
    path: String,
}

#[derive(Deserialize)]
struct RemoteSocket {
    #[serde(default)]
    path: String,
}

/// Major and minor numbers of a version such as `5.4.2` or `5.1.0-rc1`.
pub(super) fn release(version: &str) -> Option<(u32, u32)> {
    let mut parts = version.split(['.', '-', '+']);
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    Some((major, minor))
}

pub(super) fn facts(version: &[u8], info: &[u8]) -> Result<Facts, EngineError> {
    let client = json::<VersionAnswer>("version", version)?.client;
    let InfoAnswer { host, store } = json::<InfoAnswer>("info", info)?;
    if host.service_is_remote {
        return Err(EngineError::Unavailable(
            "the CLI drives a remote engine; only the local one is supported".into(),
        ));
    }
    let cgroup_version = match host.cgroup_version.as_str() {
        "v1" => Some(1),
        "v2" => Some(2),
        _ => None,
    };
    // Rootless limits need cgroup v2 and the controller delegated to the user.
    let controllers = host.cgroup_controllers.unwrap_or_default();
    let enforced = |name: &str| cgroup_version == Some(2) && controllers.iter().any(|c| c == name);
    let resolver = host.network_backend_info.and_then(|b| b.dns);
    let rootless = host.security.rootless;
    let details = [
        ("cgroup_manager", host.cgroup_manager.as_str()),
        ("network_backend", host.network_backend.as_str()),
        ("rootless_network", host.rootless_network_cmd.as_str()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), clean_text(v, MAX_TEXT)))
    .collect();
    let capabilities = Capabilities {
        kind: PODMAN_KIND,
        version: clean_text(&client.version, 64),
        api_version: client.api_version.map(|v| clean_text(&v, 64)),
        rootless,
        isolation: if rootless {
            Isolation::UserNamespace
        } else {
            Isolation::Rootful
        },
        cgroup_version,
        limits: LimitSupport {
            cpu: enforced("cpu"),
            memory: enforced("memory"),
            pids: enforced("pids"),
        },
        network_aliases: host.network_backend == "netavark"
            && resolver.is_some_and(|dns| !dns.path.is_empty()),
        labels: LabelSupport {
            containers: true,
            networks: true,
            volumes: true,
        },
        read_only_rootfs: true,
        stats: cgroup_version == Some(2),
        log_timestamps: true,
        details,
    };
    let socket = host
        .remote_socket
        .map(|s| s.path)
        .filter(|p| !p.is_empty())
        .map(|p| PathBuf::from(p.strip_prefix("unix://").unwrap_or(&p)));
    let security = host.security;
    let seccomp = Some(PathBuf::from(security.seccomp_profile_path))
        .filter(|path| security.seccomp_enabled && path.is_absolute());
    Ok(Facts {
        capabilities,
        socket,
        seccomp,
        storage: Storage::new(store),
    })
}

// --- Images and identifiers ------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ImageAnswer {
    id: String,
}

pub(super) fn image_id(stdout: &[u8]) -> Result<ImageId, EngineError> {
    let images: Vec<ImageAnswer> = json("image inspect", stdout)?;
    match images.into_iter().next() {
        Some(image) => ImageId::new(image.id),
        None => Err(EngineError::NotFound("image".into())),
    }
}

fn full_id(id: &str) -> Result<ContainerId, EngineError> {
    if id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
        ContainerId::new(id)
    } else {
        Err(untrusted("container id: 64 hexadecimal digits expected"))
    }
}

/// The identifier printed by `create`, on the last line.
pub(super) fn container_id(stdout: &[u8]) -> Result<ContainerId, EngineError> {
    let text = std::str::from_utf8(stdout).map_err(|_| untrusted("container id: not UTF-8"))?;
    full_id(text.trim_end().lines().next_back().unwrap_or(""))
}

// --- Listings --------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ListedContainer {
    id: String,
    names: Vec<String>,
    labels: Option<LabelMap>,
    state: String,
    networks: Option<Vec<String>>,
    created: i64,
}

fn state(text: &str) -> ContainerState {
    match text {
        "created" | "configured" | "initialized" => ContainerState::Created,
        "running" | "stopping" => ContainerState::Running,
        "exited" | "stopped" => ContainerState::Exited,
        _ => ContainerState::Unknown,
    }
}

/// Objects that do not match the selector are ignored before their other fields are judged, so
/// that a strange object elsewhere on the environment does not get in the way.
pub(super) fn containers(stdout: &[u8], sel: &Selector) -> Result<Vec<ContainerInfo>, EngineError> {
    let listed: Vec<ListedContainer> = json("container list", stdout)?;
    listed
        .into_iter()
        .filter_map(|c| {
            let labels = c.labels.unwrap_or_default();
            let name = c.names.into_iter().next().unwrap_or_default();
            if !sel.matches(&name, &labels) {
                return None;
            }
            Some((|| {
                Ok(ContainerInfo {
                    id: full_id(&c.id)?,
                    name: ContainerName::observed(name)?,
                    labels: clean_labels(labels),
                    state: state(&c.state),
                    networks: c
                        .networks
                        .unwrap_or_default()
                        .iter()
                        .map(|n| clean_text(n, MAX_TEXT))
                        .collect(),
                    created_at: Timestamp::from_unix(c.created),
                })
            })())
        })
        .collect()
}

#[derive(Deserialize)]
struct ListedNetwork {
    name: String,
    labels: Option<LabelMap>,
}

pub(super) fn networks(stdout: &[u8], sel: &Selector) -> Result<Vec<NetworkInfo>, EngineError> {
    let listed: Vec<ListedNetwork> = json("network list", stdout)?;
    listed
        .into_iter()
        .map(|n| (n.name, n.labels.unwrap_or_default()))
        .filter(|(name, labels)| sel.matches(name, labels))
        .map(|(name, labels)| {
            Ok(NetworkInfo {
                name: NetworkName::observed(name)?,
                labels: clean_labels(labels),
            })
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ListedVolume {
    name: String,
    labels: Option<LabelMap>,
    options: Option<BTreeMap<String, String>>,
}

pub(super) fn volumes(stdout: &[u8], sel: &Selector) -> Result<Vec<VolumeInfo>, EngineError> {
    let listed: Vec<ListedVolume> = json("volume list", stdout)?;
    listed
        .into_iter()
        .map(|v| (v.name, v.labels.unwrap_or_default()))
        .filter(|(name, labels)| sel.matches(name, labels))
        .map(|(name, labels)| {
            Ok(VolumeInfo {
                name: VolumeName::observed(name)?,
                labels: clean_labels(labels),
            })
        })
        .collect()
}

/// What one volume is: what its options tell it to mount (such a volume is a bind mount in
/// disguise), the options not known here, and its labels.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct VolumeDetails {
    pub sources: Vec<VolumeSource>,
    pub unknown_options: Vec<String>,
    pub labels: LabelMap,
}

/// A folder or device that a volume's options name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct VolumeSource {
    pub path: String,
    /// Never written through this volume, however it is mounted.
    pub read_only: bool,
}

/// Options of a volume, and of its `o` list, that name no folder.
const VOLUME_OPTIONS: [&str; 9] = [
    "type", "uid", "gid", "size", "inodes", "copy", "nocopy", "noquota", "image",
];
const MOUNT_OPTIONS: [&str; 30] = [
    "bind",
    "rbind",
    "ro",
    "rw",
    "suid",
    "nosuid",
    "dev",
    "nodev",
    "exec",
    "noexec",
    "sync",
    "async",
    "atime",
    "noatime",
    "relatime",
    "uid",
    "gid",
    "mode",
    "size",
    "nr_inodes",
    "z",
    "context",
    "copy",
    "nocopy",
    "userxattr",
    "index",
    "metacopy",
    "redirect_dir",
    "volatile",
    "defaults",
];

/// The parts of `text` between `separator`s; `\` keeps the next character as it is.
fn split_escaped(text: &str, separator: char) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut characters = text.chars();
    while let Some(c) = characters.next() {
        match c {
            '\\' => {
                let part = parts.last_mut().expect("never empty");
                // Kept for the next split, which reads it.
                if separator == ',' {
                    part.push(c);
                }
                part.extend(characters.next());
            }
            c if c == separator => parts.push(String::new()),
            c => parts.last_mut().expect("never empty").push(c),
        }
    }
    parts
}

pub(super) fn volume_details(stdout: &[u8]) -> Result<VolumeDetails, EngineError> {
    let volumes: Vec<ListedVolume> = json("volume inspect", stdout)?;
    let volume = volumes
        .into_iter()
        .next()
        .ok_or_else(|| untrusted("volume inspect: empty answer"))?;
    let mut details = VolumeDetails {
        labels: clean_labels(volume.labels.unwrap_or_default()),
        ..Default::default()
    };
    let mut mount_options = String::new();
    for (key, value) in volume.options.unwrap_or_default() {
        match key.to_ascii_lowercase().as_str() {
            "device" if !value.is_empty() => details.sources.push(VolumeSource {
                path: value,
                read_only: false,
            }),
            "device" => {}
            "o" => mount_options = value,
            known if VOLUME_OPTIONS.contains(&known) => {}
            _ => details.unknown_options.push(clean_text(&key, 100)),
        }
    }
    for option in split_escaped(&mount_options, ',') {
        let (key, value) = option.split_once('=').unwrap_or((&option, ""));
        let (folders, read_only) = match key.to_ascii_lowercase().as_str() {
            "lowerdir" | "lowerdir+" | "datadir+" => (split_escaped(value, ':'), true),
            "upperdir" | "workdir" => (split_escaped(value, ':'), false),
            "" => continue,
            known if MOUNT_OPTIONS.contains(&known) => continue,
            _ => {
                let option = format!("o={key}");
                details.unknown_options.push(clean_text(&option, 100));
                continue;
            }
        };
        details.sources.extend(
            folders
                .into_iter()
                .filter(|path| !path.is_empty())
                .map(|path| VolumeSource { path, read_only }),
        );
    }
    Ok(details)
}

// --- Inspection ------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Inspected {
    name: String,
    state: InspectedState,
    effective_caps: Option<Vec<String>>,
    #[serde(default)]
    mounts: Option<Vec<InspectedMount>>,
    host_config: HostConfig,
    config: InspectedConfig,
    network_settings: NetworkSettings,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct InspectedConfig {
    hostname: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct NetworkSettings {
    /// Absent without a network of its own.
    #[serde(default)]
    networks: Option<BTreeMap<String, JoinedNetwork>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct JoinedNetwork {
    #[serde(default)]
    aliases: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct InspectedState {
    #[serde(rename = "OOMKilled")]
    oom_killed: bool,
    #[serde(rename = "ExitCode")]
    exit_code: i32,
}

#[derive(Debug, Deserialize)]
struct InspectedMount {
    #[serde(rename = "Type")]
    kind: String,
    #[serde(rename = "Name", default)]
    name: String,
    #[serde(rename = "Source", default)]
    source: String,
    #[serde(rename = "RW")]
    writable: bool,
}

/// No default on the fields the audit relies on: if one is missing, the answer is refused
/// rather than read as "safe".
#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct HostConfig {
    privileged: bool,
    restart_policy: RestartPolicy,
    network_mode: String,
    pid_mode: String,
    ipc_mode: String,
    #[serde(rename = "UTSMode")]
    uts_mode: String,
    cap_add: Option<Vec<String>>,
    security_opt: Option<Vec<String>>,
    readonly_rootfs: bool,
    memory: i64,
    memory_swap: i64,
    nano_cpus: i64,
    pids_limit: i64,
    devices: Option<Vec<serde_json::Value>>,
    port_bindings: Option<BTreeMap<String, serde_json::Value>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RestartPolicy {
    name: String,
}

pub(super) fn inspect(stdout: &[u8]) -> Result<Inspected, EngineError> {
    let containers: Vec<Inspected> = json("inspect", stdout)?;
    containers
        .into_iter()
        .next()
        .ok_or_else(|| EngineError::NotFound("container".into()))
}

/// Whether mounting `source` gives access to an engine socket: the socket itself, a directory
/// above it, or a socket that has an engine's usual name.
pub(super) fn exposes_socket(source: &Path, engine_socket: Option<&Path>) -> bool {
    let known = ["podman.sock", "docker.sock", "containerd.sock", "crio.sock"];
    let named = source
        .file_name()
        .is_some_and(|name| known.iter().any(|k| name == *k));
    // The directories where the sockets of the user and of the system live.
    let above = ["/run/podman/podman.sock", "/run/docker.sock"]
        .iter()
        .map(Path::new)
        .chain(engine_socket)
        .any(|socket| socket.starts_with(source));
    named || above
}

impl Inspected {
    pub fn name(&self) -> Result<ContainerName, EngineError> {
        ContainerName::observed(self.name.as_str())
    }

    /// Exit codes above 128 mean "ended by a signal". A program can also return them itself:
    /// 137 and 143 are read as a stop, which is what they are in practice.
    pub fn outcome(&self) -> ExitOutcome {
        match self.state {
            InspectedState {
                oom_killed: true, ..
            } => ExitOutcome::OomKilled,
            InspectedState {
                exit_code: 137 | 143,
                ..
            } => ExitOutcome::Killed,
            InspectedState { exit_code, .. } => ExitOutcome::Exited(exit_code),
        }
    }

    pub fn volume_names(&self) -> Result<Vec<VolumeName>, EngineError> {
        self.mounts
            .iter()
            .flatten()
            .filter(|m| m.kind == "volume")
            .map(|m| VolumeName::observed(m.name.as_str()))
            .collect()
    }

    /// The volumes whose folder is mounted by its path rather than by their name.
    pub fn volume_paths(&self, storage: &Storage) -> Vec<VolumeName> {
        self.mounts
            .iter()
            .flatten()
            .filter(|m| m.kind != "volume")
            .flat_map(|m| seen_paths(&m.source))
            .filter_map(|path| VolumeName::observed(storage.volume_of(&path)?).ok())
            .collect()
    }

    /// `volumes`: what is known of each volume of the two lists above.
    pub fn posture(
        &self,
        volumes: &BTreeMap<String, VolumeDetails>,
        engine_socket: Option<&Path>,
        storage: &Storage,
    ) -> ContainerPosture {
        let config = &self.host_config;
        let limit = |value: i64| u64::try_from(value).ok().filter(|v| *v > 0);
        let memory = limit(config.memory);
        let mut writable_binds = Vec::new();
        let mut engine_socket_mounted = false;
        let mut engine_storage_mounted = false;
        let mut mounts = Vec::new();
        for mount in self.mounts.iter().flatten() {
            let volume = |name: &str, writable: bool| {
                volumes.get(name).map(|details| ObservedMount::Volume {
                    name: name.to_string(),
                    labels: details.labels.clone(),
                    unknown_options: details.unknown_options.clone(),
                    writable,
                })
            };
            let sources = if mount.kind == "volume" {
                mounts.extend(volume(&mount.name, mount.writable));
                volumes.get(&mount.name).map_or_else(Vec::new, |details| {
                    details
                        .sources
                        .iter()
                        .map(|s| (s.path.as_str(), mount.writable && !s.read_only))
                        .collect()
                })
            } else {
                vec![(mount.source.as_str(), mount.writable)]
            };
            for (source, writable) in sources {
                let paths = seen_paths(source);
                for path in &paths {
                    engine_socket_mounted |= exposes_socket(path, engine_socket);
                    match storage
                        .volume_of(path)
                        .and_then(|name| volume(&name, writable))
                    {
                        Some(found) => mounts.push(found),
                        None => engine_storage_mounted |= storage.touches(path),
                    }
                }
                if writable {
                    writable_binds.push(clean_text(source, 4096));
                }
                mounts.push(ObservedMount::Path { paths, writable });
            }
        }
        let network_names = self
            .network_settings
            .networks
            .iter()
            .flat_map(BTreeMap::values)
            .flat_map(|n| n.aliases.iter().flatten())
            .chain(std::iter::once(&self.config.hostname))
            .map(|name| clean_text(name, MAX_TEXT))
            .collect();
        let network = config.network_mode.as_str();
        ContainerPosture {
            privileged: config.privileged,
            // Podman says `no` for none, `never` included: anything else may restart.
            restarts: config.restart_policy.name != "no",
            // `ns:<path>` joins an arbitrary namespace: nothing proves it is not this one.
            shares_environment_network: network == "host" || network.starts_with("ns:"),
            environment_namespaces: [
                ("pid", &config.pid_mode),
                ("ipc", &config.ipc_mode),
                ("uts", &config.uts_mode),
            ]
            .into_iter()
            .filter(|(_, mode)| *mode == "host" || mode.starts_with("ns:"))
            .map(|(name, _)| name.to_string())
            .collect(),
            joined_container: network
                .strip_prefix("container:")
                .map(|id| clean_text(id, MAX_TEXT)),
            joined_namespaces: [&config.pid_mode, &config.ipc_mode, &config.uts_mode]
                .into_iter()
                .filter_map(|mode| mode.strip_prefix("container:"))
                .map(|id| clean_text(id, MAX_TEXT))
                .collect(),
            capabilities_added: clean_list(config.cap_add.as_deref()),
            effective_capabilities: clean_list(self.effective_caps.as_deref()),
            no_new_privileges: config
                .security_opt
                .iter()
                .flatten()
                .any(|o| matches!(o.as_str(), "no-new-privileges" | "no-new-privileges:true")),
            read_only_rootfs: config.readonly_rootfs,
            limits: ObservedLimits {
                #[allow(clippy::cast_precision_loss)]
                cpus: limit(config.nano_cpus).map(|n| n as f64 / 1e9),
                memory_bytes: memory,
                pids: limit(config.pids_limit),
            },
            // The value is memory plus swap; -1 is unlimited.
            swap_beyond_memory: memory.is_some() && config.memory_swap != config.memory,
            devices: config
                .devices
                .iter()
                .flatten()
                .map(|d| {
                    let path = d.get("PathOnHost").and_then(|p| p.as_str());
                    clean_text(path.unwrap_or("unknown"), MAX_TEXT)
                })
                .collect(),
            published_ports: config
                .port_bindings
                .iter()
                .flatten()
                .flat_map(|(port, bindings)| published(port, bindings))
                .collect(),
            writable_binds,
            engine_socket_mounted,
            engine_storage_mounted,
            mounts,
            network_names,
        }
    }
}

/// Where a port of the container is published. One without a readable binding is still published.
fn published(port: &str, bindings: &serde_json::Value) -> Vec<PublishedPort> {
    let at = |binding: Option<&serde_json::Value>| {
        let text = |field: &str| binding?.get(field)?.as_str();
        PublishedPort {
            container: clean_text(port, MAX_TEXT),
            address: text("HostIp").and_then(|ip| ip.parse().ok()),
            // 0 lets the engine choose.
            port: text("HostPort")
                .and_then(|p| p.parse().ok())
                .filter(|p| *p != 0),
        }
    };
    match bindings.as_array() {
        Some(list) if !list.is_empty() => list.iter().map(|b| at(Some(b))).collect(),
        _ => vec![at(None)],
    }
}

/// The path as the engine reports it, which is the one it was given, then with its symbolic
/// links followed when that leads elsewhere.
fn seen_paths(source: &str) -> Vec<PathBuf> {
    let given = PathBuf::from(source);
    let real = std::fs::canonicalize(&given)
        .ok()
        .filter(|real| *real != given);
    std::iter::once(given).chain(real).collect()
}

fn clean_list(list: Option<&[String]>) -> Vec<String> {
    list.unwrap_or_default()
        .iter()
        .map(|text| clean_text(text, MAX_TEXT))
        .collect()
}

// --- Stats -----------------------------------------------------------------

#[derive(Deserialize)]
struct ListedStats {
    id: String,
    name: String,
    cpu_percent: String,
    mem_usage: String,
    pids: String,
}

/// `--` is what the CLI prints for a value it does not have.
fn percent(text: &str) -> Option<f64> {
    if text == "--" {
        return Some(0.0);
    }
    let value: f64 = text.strip_suffix('%')?.parse().ok()?;
    (value.is_finite() && value >= 0.0).then_some(value)
}

/// `53.25kB`, `67.11MB`, `1.5GiB`.
fn size(text: &str) -> Option<u64> {
    if text == "--" {
        return Some(0);
    }
    let split = text.find(|c: char| !c.is_ascii_digit() && c != '.')?;
    let (number, unit) = text.split_at(split);
    let factor: f64 = match unit {
        "B" => 1.0,
        "kB" | "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        "PB" => 1e15,
        "KiB" => 1024.0,
        "MiB" => 1_048_576.0,
        "GiB" => 1_073_741_824.0,
        "TiB" => 1_099_511_627_776.0,
        _ => return None,
    };
    let value = number.parse::<f64>().ok()? * factor;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    (value.is_finite() && (0.0..=9e18).contains(&value)).then_some(value.round() as u64)
}

/// Entries for containers that were not asked for are ignored.
pub(super) fn stats(
    stdout: &[u8],
    asked: &[ContainerId],
) -> Result<Vec<ContainerStats>, EngineError> {
    let listed: Vec<ListedStats> = json("stats", stdout)?;
    listed
        .into_iter()
        // The CLI prints a short identifier; a caller may also have asked by name.
        .filter(|s| {
            asked.iter().any(|id| {
                id.as_str() == s.name || (s.id.len() >= 12 && id.as_str().starts_with(&s.id))
            })
        })
        .map(|s| {
            let bad = || untrusted("stats: unexpected number");
            let (used, limit) = match s.mem_usage.split_once(" / ") {
                Some(pair) => pair,
                None if s.mem_usage == "--" => ("--", "--"),
                None => return Err(bad()),
            };
            Ok(ContainerStats {
                name: ContainerName::observed(s.name)?,
                cpu_percent: percent(&s.cpu_percent).ok_or_else(bad)?,
                mem_bytes: size(used).ok_or_else(bad)?,
                mem_limit_bytes: size(limit).ok_or_else(bad)?,
                pids: match s.pids.as_str() {
                    "--" => 0,
                    n => n.parse().map_err(|_| bad())?,
                },
            })
        })
        .collect()
}

// --- Logs ------------------------------------------------------------------

/// Merge the container's two output streams by time. A line without a timestamp is a warning of
/// the CLI itself, not of the container: it is dropped.
pub(super) fn logs(
    container: &ContainerName,
    streams: [Vec<String>; 2],
    query: &LogQuery,
) -> Vec<LogLine> {
    let mut lines: Vec<LogLine> = streams
        .iter()
        .flatten()
        .filter_map(|line| {
            let (time, text) = line.split_once(' ').unwrap_or((line, ""));
            Some(LogLine {
                container: container.clone(),
                time: Timestamp::parse(time.trim_end())?,
                text: clean_text(text, MAX_LOG_LINE_CHARS),
            })
        })
        .collect();
    lines.sort_by_key(|line| line.time);
    let excess = lines.len().saturating_sub(query.lines());
    lines.drain(..excess);
    lines
}

#[cfg(test)]
#[path = "parse_tests.rs"]
mod tests;
