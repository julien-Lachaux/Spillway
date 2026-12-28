//! The security baseline (spec section 9) applied to a container that a project command
//! started. Pure functions; [`crate::workspace::audit`] runs them on a workspace.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::net::Ipv4Addr;
use std::path::{Component, Path, PathBuf};

use crate::{
    clean_text, AddedCapability, ContainerPosture, ObservedMount, PublishedPort, ResourceLimits,
};

/// Error code of a workspace whose containers break the baseline.
pub const POSTURE_VIOLATION: &str = "posture_violation";

/// Code of the warning about a mount that is shared, but allowed: see [`SharedMount`].
pub const SHARED_MOUNT: &str = "shared_mount";

/// Code of the warning about a limit above the applicable one.
pub const LIMIT_EXCEEDED: &str = "limit_exceeded";

/// A broken criterion. Any violation fails the workspace; none is a warning. A limit that exists
/// but is too high is not one: see [`Excess`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Violation {
    EngineSocketMounted,
    Privileged,
    /// Capabilities held outside the allowlist, the engine's default set included.
    CapabilitiesNotAllowed(Vec<String>),
    NewPrivilegesAllowed,
    DeviceAccess,
    NoCpuLimit,
    NoMemoryLimit,
    NoPidsLimit,
    EnvironmentNetwork,
    EnvironmentNamespace(Vec<String>),
    /// Joined the network namespace of a container outside the workspace.
    ForeignContainerNetwork,
    /// Joined the process, IPC or host name namespace of a container outside the workspace.
    ForeignContainerNamespace,
    /// Those that the workspace may not publish.
    PublishedPorts(Vec<PublishedPort>),
    /// Takes the network name or alias of another workspace.
    ForeignName {
        name: String,
        workspace: String,
    },
    /// Not of this workspace, and answers to one of its names on the shared network.
    TakesName(String),
    /// Mounts a path that [`MountRules`] protects.
    ProtectedMount {
        path: String,
        what: String,
    },
    ForeignVolume {
        volume: String,
        workspace: String,
        /// The container of that workspace which shows it, when the volume itself does not say.
        holder: Option<String>,
    },
    /// Can write to a path that is not of the workspace.
    WritableOutside(String),
    /// Can write to a volume that no name or label gives to the workspace.
    WritableVolume(String),
    EngineStorageMounted,
    RestartPolicy,
    /// The engine could not describe the container, so nothing proves it is safe.
    NotInspectable(String),
}

impl Violation {
    /// Number of the criterion in section 9 of the spec.
    pub fn criterion(&self) -> u8 {
        match self {
            Self::EngineSocketMounted => 2,
            Self::Privileged
            | Self::CapabilitiesNotAllowed(_)
            | Self::NewPrivilegesAllowed
            | Self::DeviceAccess => 3,
            Self::NoCpuLimit | Self::NoMemoryLimit | Self::NoPidsLimit => 4,
            Self::EnvironmentNetwork
            | Self::EnvironmentNamespace(_)
            | Self::ForeignContainerNetwork
            | Self::ForeignContainerNamespace
            | Self::PublishedPorts(_) => 5,
            Self::NotInspectable(_) => 8,
            Self::ForeignName { .. } | Self::TakesName(_) => 10,
            Self::ProtectedMount { .. }
            | Self::ForeignVolume { .. }
            | Self::WritableOutside(_)
            | Self::WritableVolume(_)
            | Self::EngineStorageMounted => 11,
            Self::RestartPolicy => 12,
        }
    }
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EngineSocketMounted => f.write_str("the container engine socket is mounted"),
            Self::Privileged => f.write_str("privileged container"),
            Self::CapabilitiesNotAllowed(caps) => {
                write!(f, "capabilities not allowed: {}", caps.join(", "))
            }
            Self::NewPrivilegesAllowed => f.write_str("no-new-privileges is off"),
            Self::DeviceAccess => f.write_str("access to devices of the environment"),
            Self::NoCpuLimit => f.write_str("no CPU limit"),
            Self::NoMemoryLimit => f.write_str("no memory limit"),
            Self::NoPidsLimit => f.write_str("no PIDs limit"),
            Self::EnvironmentNetwork => f.write_str("shares the environment's network"),
            Self::EnvironmentNamespace(names) => {
                write!(f, "shares environment namespaces: {}", names.join(", "))
            }
            Self::ForeignContainerNetwork => {
                f.write_str("shares the network of a container outside the workspace")
            }
            Self::ForeignContainerNamespace => {
                f.write_str("shares a namespace of a container outside the workspace")
            }
            Self::PublishedPorts(ports) => {
                let ports: Vec<_> = ports.iter().map(ToString::to_string).collect();
                write!(
                    f,
                    "published ports: {} (only the workspace's reserved ports, on {PUBLISH_ADDRESS}, are allowed)",
                    ports.join("; ")
                )
            }
            Self::NotInspectable(why) => write!(f, "cannot be inspected: {why}"),
            Self::ForeignName { name, workspace } => write!(
                f,
                "takes the network name or alias {name} of workspace {workspace}"
            ),
            Self::TakesName(name) => write!(
                f,
                "takes the network name or alias {name} of this workspace without belonging to it"
            ),
            Self::ProtectedMount { path, what } => write!(f, "mounts {path}: {what}"),
            Self::ForeignVolume {
                volume,
                workspace,
                holder,
            } => {
                write!(f, "mounts the volume {volume} of workspace {workspace}")?;
                match holder {
                    Some(c) => write!(f, " (held by {c}: remove it if it is left over)"),
                    None => Ok(()),
                }
            }
            Self::WritableOutside(path) => write!(
                f,
                "can write to {path}, outside the workspace: mount it read-only, or use the \
                 worktree or a volume of the workspace"
            ),
            Self::WritableVolume(volume) => write!(
                f,
                "can write to the volume {volume}, which is not the workspace's: mount it \
                 read-only, or name it after the workspace"
            ),
            Self::EngineStorageMounted => f.write_str("mounts the storage of the container engine"),
            Self::RestartPolicy => f.write_str("has a restart policy"),
        }
    }
}

/// A read-only mount that reaches beyond the workspace and is allowed: reported as a warning, it
/// never fails the workspace. A writable one is a [`Violation`] (operator decision, 2026-12-26).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SharedMount {
    /// A path that [`MountRules::warn_only`] names.
    Path { path: String, what: String },
    /// A volume that no name or label gives to a workspace, mounted read-only here and also
    /// mounted by another workspace.
    Volume {
        volume: String,
        workspace: String,
        holder: String,
    },
    /// A volume with options Spillway does not know: what they reach is not judged.
    Options {
        volume: String,
        options: Vec<String>,
    },
}

impl fmt::Display for SharedMount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Path { path, what } => write!(f, "mounts {path}: {what}"),
            Self::Volume {
                volume,
                workspace,
                holder,
            } => write!(
                f,
                "mounts the volume {volume}, also mounted by workspace {workspace} ({holder}): \
                 what is read there may come from it"
            ),
            Self::Options { volume, options } => write!(
                f,
                "mounts the volume {volume}, with options Spillway does not know: {}",
                options.join(", ")
            ),
        }
    }
}

/// The only address a container of a workspace may publish a port on: other machines cannot reach it.
pub const PUBLISH_ADDRESS: Ipv4Addr = Ipv4Addr::LOCALHOST;

static NO_PORT: BTreeSet<u16> = BTreeSet::new();

/// What of the environment the containers of a workspace may mount. A writable mount is refused
/// unless it is inside a folder that Spillway itself gives to the workspace ([`Self::allow`]). A
/// read-only one is refused when its source is a protected path, inside one, or above one, unless
/// it is inside a folder given to the workspace. Also the ports it may publish, none unless given.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MountRules {
    forbidden: Vec<(PathBuf, String)>,
    allowed: Vec<PathBuf>,
    allowed_read_only: Vec<PathBuf>,
    warned: Vec<(PathBuf, String)>,
    lent: BTreeMap<String, MountRules>,
    ports: BTreeSet<u16>,
    lent_ports: BTreeMap<String, BTreeSet<u16>>,
}

impl MountRules {
    /// Give the rules of another workspace whose names begin like this one's: its containers are
    /// audited here, as its own.
    pub fn lend(&mut self, slug: impl Into<String>, rules: MountRules) {
        self.lent.insert(slug.into(), rules);
    }

    /// The rules of `slug`, these ones when none were given.
    pub(crate) fn of(&self, slug: &str) -> &MountRules {
        self.lent.get(slug).unwrap_or(self)
    }

    /// The containers of the workspace may publish these ports of the environment, on
    /// [`PUBLISH_ADDRESS`] only.
    pub fn allow_ports(&mut self, ports: impl IntoIterator<Item = u16>) {
        self.ports.extend(ports);
    }

    /// The ports of another workspace whose names begin like this one's, as [`Self::lend`].
    pub fn lend_ports(&mut self, slug: impl Into<String>, ports: impl IntoIterator<Item = u16>) {
        self.lent_ports
            .insert(slug.into(), ports.into_iter().collect());
    }

    /// The ports of this workspace, or of the `longer` one: none when they were not given, never
    /// this one's.
    pub(crate) fn ports_of(&self, longer: Option<&str>) -> &BTreeSet<u16> {
        longer.map_or(&self.ports, |slug| {
            self.lent_ports.get(slug).unwrap_or(&NO_PORT)
        })
    }

    /// `what`: why, as the refusal says it.
    pub fn forbid(&mut self, path: impl Into<PathBuf>, what: &str) {
        self.forbidden.push((path.into(), what.to_string()));
    }

    /// The folder and everything in it, although it is inside a protected one.
    pub fn allow(&mut self, path: impl Into<PathBuf>) {
        self.allowed.push(path.into());
    }

    pub fn allow_read_only(&mut self, path: impl Into<PathBuf>) {
        self.allowed_read_only.push(path.into());
    }

    /// The folder and everything in it may be mounted read-only, although it is inside a protected
    /// one, with a warning that says `what` it is.
    pub fn warn_only(&mut self, path: impl Into<PathBuf>, what: &str) {
        self.warned.push((path.into(), what.to_string()));
    }

    /// What to warn about, for a `path` of [`Self::warn_only`].
    fn warned(&self, path: &Path) -> Option<&str> {
        if climbs(path) {
            return None;
        }
        self.warned
            .iter()
            .find(|(f, _)| path.starts_with(f))
            .map(|(_, what)| what.as_str())
    }

    /// Why `path` cannot be mounted. A relative one is not a path of the environment.
    fn refused(&self, path: &Path, writable: bool) -> Option<Violation> {
        if !path.is_absolute() {
            return None;
        }
        let climbs = climbs(path);
        let inside = |folders: &[PathBuf]| folders.iter().any(|f| path.starts_with(f));
        if !climbs && (inside(&self.allowed) || (!writable && inside(&self.allowed_read_only))) {
            return None;
        }
        let shown = clean_text(&path.to_string_lossy(), 500);
        if self.warned(path).is_none() {
            let protected = self
                .forbidden
                .iter()
                .find(|(f, _)| climbs || path.starts_with(f) || f.starts_with(path));
            if let Some((_, what)) = protected {
                return Some(Violation::ProtectedMount {
                    path: shown,
                    what: what.clone(),
                });
            }
        }
        writable.then_some(Violation::WritableOutside(shown))
    }
}

/// `..` would make a path look like it is inside a folder that it leaves.
fn climbs(path: &Path) -> bool {
    path.components().any(|c| c == Component::ParentDir)
}

/// The mounted paths of a container that `rules` only warn about.
pub fn shared_paths(posture: &ContainerPosture, rules: &MountRules) -> Vec<SharedMount> {
    posture
        .mounts
        .iter()
        .filter_map(|mount| match mount {
            ObservedMount::Path { writable: true, .. } => None,
            ObservedMount::Path { paths, .. } => paths.iter().find_map(|path| {
                let what = rules.warned(path)?;
                Some(SharedMount::Path {
                    path: clean_text(&path.to_string_lossy(), 500),
                    what: what.to_string(),
                })
            }),
            ObservedMount::Volume {
                name,
                unknown_options,
                ..
            } => (!unknown_options.is_empty()).then(|| SharedMount::Options {
                volume: clean_text(name, 100),
                options: unknown_options.iter().map(|o| clean_text(o, 100)).collect(),
            }),
        })
        .collect()
}

/// The mounts of a container that `rules` refuse, and the engine's storage.
pub fn mount_violations(posture: &ContainerPosture, rules: &MountRules) -> Vec<Violation> {
    let mut found: Vec<Violation> = posture
        .mounts
        .iter()
        .filter_map(|mount| match mount {
            // What a link leads to says more than the link: a protected path is named first.
            ObservedMount::Path { paths, writable } => {
                let mut refused: Vec<_> = paths
                    .iter()
                    .filter_map(|path| rules.refused(path, *writable))
                    .collect();
                let protected = refused
                    .iter()
                    .position(|v| matches!(v, Violation::ProtectedMount { .. }));
                (!refused.is_empty()).then(|| refused.swap_remove(protected.unwrap_or(0)))
            }
            ObservedMount::Volume { .. } => None,
        })
        .collect();
    if posture.engine_storage_mounted {
        found.push(Violation::EngineStorageMounted);
    }
    found
}

/// A limit that is set, but above the applicable one (the project's declared value, else the
/// environment's). A warning: it never fails the workspace (operator decision, 2026-12-22).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Excess {
    Cpus { value: f64, limit: f64 },
    Memory { value: u64, limit: u64 },
    Pids { value: u64, limit: u64 },
}

impl Excess {
    /// Number of the criterion in section 9 of the spec.
    pub fn criterion(&self) -> u8 {
        4
    }
}

impl fmt::Display for Excess {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (what, value, limit) = match self {
            Self::Cpus { value, limit } => ("CPU", value.to_string(), limit.to_string()),
            Self::Memory { value, limit } => ("memory", memory_text(*value), memory_text(*limit)),
            Self::Pids { value, limit } => ("PIDs", value.to_string(), limit.to_string()),
        };
        write!(
            f,
            "{what} limit {value} is above the applicable limit {limit}"
        )
    }
}

/// `512m` for a whole number of MiB, else the number of bytes.
fn memory_text(bytes: u64) -> String {
    const MIB: u64 = 1 << 20;
    if bytes.is_multiple_of(MIB) {
        format!("{}m", bytes / MIB)
    } else {
        format!("{bytes} bytes")
    }
}

/// Weaker than recommended, but allowed: criterion 6 says "where possible", and the swap rule
/// of criterion 4 covers containers created through the trait.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Advisory {
    WritableRootfs,
    WritableBinds(Vec<String>),
    SwapBeyondMemory,
}

/// The criteria a container breaks. `siblings`: identifiers of the containers audited together,
/// whose network this one may join. `ports`: those of the environment it may publish, on
/// [`PUBLISH_ADDRESS`].
pub fn audit(
    posture: &ContainerPosture,
    siblings: &[&str],
    ports: &BTreeSet<u16>,
) -> Vec<Violation> {
    let mut found = Vec::new();
    let mut check = |broken: bool, violation: Violation| {
        if broken {
            found.push(violation);
        }
    };
    check(
        posture.engine_socket_mounted,
        Violation::EngineSocketMounted,
    );
    check(posture.privileged, Violation::Privileged);
    check(posture.restarts, Violation::RestartPolicy);
    let mut caps: Vec<String> = posture
        .capabilities_added
        .iter()
        .chain(&posture.effective_capabilities)
        .filter(|cap| !AddedCapability::ALL.iter().any(|a| a.as_str() == *cap))
        .cloned()
        .collect();
    caps.sort_unstable();
    caps.dedup();
    check(
        !caps.is_empty() && !posture.privileged,
        Violation::CapabilitiesNotAllowed(caps),
    );
    check(!posture.no_new_privileges, Violation::NewPrivilegesAllowed);
    check(!posture.devices.is_empty(), Violation::DeviceAccess);
    check(posture.limits.cpus.is_none(), Violation::NoCpuLimit);
    check(
        posture.limits.memory_bytes.is_none(),
        Violation::NoMemoryLimit,
    );
    check(posture.limits.pids.is_none(), Violation::NoPidsLimit);
    check(
        posture.shares_environment_network,
        Violation::EnvironmentNetwork,
    );
    check(
        !posture.environment_namespaces.is_empty(),
        Violation::EnvironmentNamespace(posture.environment_namespaces.clone()),
    );
    check(
        posture
            .joined_container
            .as_deref()
            .is_some_and(|id| !siblings.contains(&id)),
        Violation::ForeignContainerNetwork,
    );
    check(
        posture
            .joined_namespaces
            .iter()
            .any(|id| !siblings.contains(&id.as_str())),
        Violation::ForeignContainerNamespace,
    );
    let refused: Vec<_> = posture
        .published_ports
        .iter()
        .filter(|p| {
            p.address != Some(PUBLISH_ADDRESS.into())
                || !p.port.is_some_and(|port| ports.contains(&port))
        })
        .cloned()
        .collect();
    check(!refused.is_empty(), Violation::PublishedPorts(refused));
    found
}

/// The limits of a container that are above the applicable ones. A missing limit is not listed
/// here: it is a [`Violation`].
pub fn excesses(posture: &ContainerPosture, applicable: &ResourceLimits) -> Vec<Excess> {
    // Engines count in billionths of a CPU: compare at that precision.
    let nano = |cpus: f64| (cpus * 1e9).round();
    let mut found = Vec::new();
    if let Some(value) = posture.limits.cpus {
        let limit = applicable.cpus();
        if nano(value) > nano(limit) {
            found.push(Excess::Cpus { value, limit });
        }
    }
    if let Some(value) = posture.limits.memory_bytes {
        let limit = applicable.memory_bytes();
        if value > limit {
            found.push(Excess::Memory { value, limit });
        }
    }
    if let Some(value) = posture.limits.pids {
        let limit = u64::from(applicable.pids());
        if value > limit {
            found.push(Excess::Pids { value, limit });
        }
    }
    found
}

pub fn advisories(posture: &ContainerPosture) -> Vec<Advisory> {
    let mut found = Vec::new();
    if !posture.read_only_rootfs {
        found.push(Advisory::WritableRootfs);
    }
    if !posture.writable_binds.is_empty() {
        found.push(Advisory::WritableBinds(posture.writable_binds.clone()));
    }
    if posture.swap_beyond_memory {
        found.push(Advisory::SwapBeyondMemory);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ObservedLimits;

    fn safe() -> ContainerPosture {
        ContainerPosture {
            no_new_privileges: true,
            read_only_rootfs: true,
            limits: ObservedLimits {
                cpus: Some(1.0),
                memory_bytes: Some(1 << 26),
                pids: Some(64),
            },
            ..Default::default()
        }
    }

    fn port(address: &str, port: u16) -> PublishedPort {
        PublishedPort {
            container: "80/tcp".into(),
            address: Some(address.parse().unwrap()),
            port: Some(port),
        }
    }

    #[test]
    fn only_a_given_port_on_the_loopback_address_may_be_published() {
        let given = BTreeSet::from([20000, 20001]);
        let mut posture = safe();
        posture.published_ports = vec![port("127.0.0.1", 20000), port("127.0.0.1", 20001)];
        assert_eq!(audit(&posture, &[], &given), []);

        let every_address = PublishedPort {
            address: None,
            ..port("127.0.0.1", 20000)
        };
        let any_port = PublishedPort {
            port: None,
            ..port("127.0.0.1", 20000)
        };
        for refused in [
            port("127.0.0.1", 20002),
            port("0.0.0.0", 20000),
            port("127.0.0.2", 20000),
            port("192.0.2.1", 20000),
            port("::", 20000),
            port("::1", 20000),
            port("::ffff:127.0.0.1", 20000),
            every_address,
            any_port,
        ] {
            // Only the port at fault is named.
            posture.published_ports = vec![port("127.0.0.1", 20001), refused.clone()];
            let expected = Violation::PublishedPorts(vec![refused]);
            assert_eq!(audit(&posture, &[], &given), [expected]);
        }
    }

    #[test]
    fn a_safe_container_has_nothing_to_report() {
        assert_eq!(audit(&safe(), &[], &NO_PORT), []);
        assert_eq!(advisories(&safe()), []);
    }

    #[test]
    fn each_broken_criterion_is_reported_alone() {
        type Break = fn(&mut ContainerPosture);
        let cases: [(Break, Violation, u8); 12] = [
            (
                |p| p.engine_socket_mounted = true,
                Violation::EngineSocketMounted,
                2,
            ),
            (|p| p.privileged = true, Violation::Privileged, 3),
            (|p| p.restarts = true, Violation::RestartPolicy, 12),
            (
                |p| p.capabilities_added = vec!["CAP_SYS_ADMIN".into()],
                Violation::CapabilitiesNotAllowed(vec!["CAP_SYS_ADMIN".into()]),
                3,
            ),
            (
                |p| p.no_new_privileges = false,
                Violation::NewPrivilegesAllowed,
                3,
            ),
            (
                |p| p.devices = vec!["/dev/x".into()],
                Violation::DeviceAccess,
                3,
            ),
            (|p| p.limits.cpus = None, Violation::NoCpuLimit, 4),
            (
                |p| p.limits.memory_bytes = None,
                Violation::NoMemoryLimit,
                4,
            ),
            (|p| p.limits.pids = None, Violation::NoPidsLimit, 4),
            (
                |p| p.shares_environment_network = true,
                Violation::EnvironmentNetwork,
                5,
            ),
            (
                |p| p.environment_namespaces = vec!["pid".into()],
                Violation::EnvironmentNamespace(vec!["pid".into()]),
                5,
            ),
            (
                |p| p.published_ports = vec![port("127.0.0.1", 20000)],
                Violation::PublishedPorts(vec![port("127.0.0.1", 20000)]),
                5,
            ),
        ];
        for (break_it, expected, criterion) in cases {
            let mut posture = safe();
            break_it(&mut posture);
            assert_eq!(expected.criterion(), criterion);
            assert!(!expected.to_string().is_empty());
            assert_eq!(audit(&posture, &[], &NO_PORT), [expected]);
        }
    }

    #[test]
    fn the_engine_default_capability_set_is_not_accepted() {
        let mut posture = safe();
        posture.effective_capabilities = vec!["CAP_CHOWN".into(), "CAP_SYS_CHROOT".into()];
        assert_eq!(
            audit(&posture, &[], &NO_PORT),
            [Violation::CapabilitiesNotAllowed(vec![
                "CAP_SYS_CHROOT".into()
            ])]
        );
        posture.effective_capabilities = vec!["CAP_CHOWN".into(), "CAP_SETUID".into()];
        assert_eq!(audit(&posture, &[], &NO_PORT), []);
    }

    #[test]
    fn a_joined_network_must_belong_to_the_workspace() {
        let mut posture = safe();
        posture.joined_container = Some("abc".into());
        assert_eq!(audit(&posture, &["abc"], &NO_PORT), []);
        assert_eq!(
            audit(&posture, &["def"], &NO_PORT),
            [Violation::ForeignContainerNetwork]
        );
    }

    #[test]
    fn a_limit_above_the_applicable_one_is_a_warning_not_a_violation() {
        let applicable = ResourceLimits::new(1.0, 64 << 20, 64).unwrap();
        assert_eq!(excesses(&safe(), &applicable), []);

        let mut posture = safe();
        posture.limits = ObservedLimits {
            cpus: Some(1.5),
            memory_bytes: Some((64 << 20) + 1),
            pids: Some(65),
        };
        assert_eq!(audit(&posture, &[], &NO_PORT), []);
        let found = excesses(&posture, &applicable);
        let text: Vec<_> = found.iter().map(ToString::to_string).collect();
        assert_eq!(
            text,
            [
                "CPU limit 1.5 is above the applicable limit 1",
                "memory limit 67108865 bytes is above the applicable limit 64m",
                "PIDs limit 65 is above the applicable limit 64",
            ]
        );
        assert!(found.iter().all(|e| e.criterion() == 4));
    }

    #[test]
    fn a_missing_limit_is_a_violation_not_an_excess() {
        let applicable = ResourceLimits::new(0.01, 8 << 20, 1).unwrap();
        let mut posture = safe();
        posture.limits = ObservedLimits::default();
        assert_eq!(excesses(&posture, &applicable), []);
        assert_eq!(
            audit(&posture, &[], &NO_PORT),
            [
                Violation::NoCpuLimit,
                Violation::NoMemoryLimit,
                Violation::NoPidsLimit
            ]
        );
    }

    #[test]
    fn criterion_six_only_advises() {
        let mut posture = safe();
        posture.read_only_rootfs = false;
        posture.writable_binds = vec!["/srv/x".into()];
        posture.swap_beyond_memory = true;
        assert_eq!(audit(&posture, &[], &NO_PORT), []);
        assert_eq!(advisories(&posture).len(), 3);
    }
}
