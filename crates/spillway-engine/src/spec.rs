//! What a caller may ask for. The types cannot express privileged mode, the environment's
//! network or PID namespace, device access or an unlimited container; [`ContainerSpec::validate`]
//! refuses what a type cannot rule out (an engine socket reached through a bind mount).

use std::collections::BTreeMap;
use std::time::Duration;

use crate::{
    CapabilityName, ContainerName, DnsLabel, EngineError, GroupName, ImageRef, Labels, NetworkName,
    Timestamp, VolumeName,
};

/// Most log lines one query returns (the `workspace.logs` contract's maximum).
pub const MAX_LOG_TAIL: u32 = 5000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullPolicy {
    /// Never contact a registry: the image must be present.
    Never,
    Missing,
    Always,
}

/// CPU, memory and PIDs. Always set, never unlimited.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResourceLimits {
    cpus: f64,
    memory_bytes: u64,
    pids: u32,
}

impl ResourceLimits {
    /// Smallest memory limit accepted; container runtimes need a few megabytes to start.
    pub const MIN_MEMORY_BYTES: u64 = 8 * 1024 * 1024;

    pub fn new(cpus: f64, memory_bytes: u64, pids: u32) -> Result<Self, EngineError> {
        if !(0.01..=1024.0).contains(&cpus) {
            return Err(bad("cpus: expected 0.01 to 1024"));
        }
        if !(Self::MIN_MEMORY_BYTES..=1 << 50).contains(&memory_bytes) {
            return Err(bad("memory_bytes: expected 8 MiB to 1 PiB"));
        }
        if !(1..=4_194_304).contains(&pids) {
            return Err(bad("pids: expected 1 to 4194304"));
        }
        Ok(Self {
            cpus,
            memory_bytes,
            pids,
        })
    }

    /// The applicable limits of a project's workspace containers: what the project declares, and
    /// `self` (the environment's values) for the rest. Refuses a declared value out of bounds.
    pub fn with_declared(&self, declared: &DeclaredLimits) -> Result<Self, EngineError> {
        Self::new(
            declared.cpus.unwrap_or(self.cpus),
            declared.memory_bytes.unwrap_or(self.memory_bytes),
            declared.pids.unwrap_or(self.pids),
        )
    }

    pub fn cpus(&self) -> f64 {
        self.cpus
    }

    pub fn memory_bytes(&self) -> u64 {
        self.memory_bytes
    }

    pub fn pids(&self) -> u32 {
        self.pids
    }
}

/// The limits a project declares for its workspace containers (`[workspace.limits]` of its
/// definition). `None`: not declared. Untrusted until [`ResourceLimits::with_declared`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DeclaredLimits {
    pub cpus: Option<f64>,
    pub memory_bytes: Option<u64>,
    pub pids: Option<u32>,
}

/// The only Linux capabilities a container may hold, whoever creates it: the one list of the
/// engine, read by the posture audit too (operator decision, 2026-12-22). The Bash tooling has the
/// same list (`ALLOWED_CAPABILITIES`); one of its tests compares them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddedCapability {
    Chown,
    DacOverride,
    Fowner,
    Kill,
    NetBindService,
    Setgid,
    Setuid,
}

impl AddedCapability {
    pub const ALL: [Self; 7] = [
        Self::Chown,
        Self::DacOverride,
        Self::Fowner,
        Self::Kill,
        Self::NetBindService,
        Self::Setgid,
        Self::Setuid,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Chown => "CAP_CHOWN",
            Self::DacOverride => "CAP_DAC_OVERRIDE",
            Self::Fowner => "CAP_FOWNER",
            Self::Kill => "CAP_KILL",
            Self::NetBindService => "CAP_NET_BIND_SERVICE",
            Self::Setgid => "CAP_SETGID",
            Self::Setuid => "CAP_SETUID",
        }
    }
}

/// Every capability is dropped and `no_new_privileges` is on, always; neither is a field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Security {
    pub read_only_rootfs: bool,
    pub cap_add: Vec<AddedCapability>,
    /// `user[:group]` inside the container. `None`: the image's user.
    pub user: Option<String>,
}

impl Default for Security {
    fn default() -> Self {
        Self {
            read_only_rootfs: true,
            cap_add: Vec::new(),
            user: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mount {
    Bind {
        source: String,
        target: String,
        read_only: bool,
    },
    Volume {
        name: VolumeName,
        target: String,
        read_only: bool,
    },
    Tmpfs {
        target: String,
        size_bytes: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkAttachment {
    pub network: NetworkName,
    pub aliases: Vec<DnsLabel>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContainerSpec {
    pub name: ContainerName,
    pub image: ImageRef,
    /// Arguments given to the image's entry point; empty: the image's own command. An argument
    /// list, never a shell string.
    pub argv: Vec<String>,
    /// Run `argv` itself: the image's entry point is not used.
    pub skip_entrypoint: bool,
    /// The whole environment Spillway adds. Nothing is inherited from the calling process.
    pub env: BTreeMap<String, String>,
    pub workdir: Option<String>,
    pub mounts: Vec<Mount>,
    /// Empty: no network at all.
    pub networks: Vec<NetworkAttachment>,
    pub labels: Labels,
    pub resources: ResourceLimits,
    /// Counted against the limits of this group too, which must exist.
    pub group: Option<GroupName>,
    pub security: Security,
    pub stop_timeout: Duration,
}

impl ContainerSpec {
    /// A spec with the secure defaults: read-only root filesystem, no capability, no network,
    /// no mount, empty environment.
    pub fn new(
        name: ContainerName,
        image: ImageRef,
        labels: Labels,
        resources: ResourceLimits,
    ) -> Self {
        Self {
            name,
            image,
            argv: Vec::new(),
            skip_entrypoint: false,
            env: BTreeMap::new(),
            workdir: None,
            mounts: Vec::new(),
            networks: Vec::new(),
            labels,
            resources,
            group: None,
            security: Security::default(),
            stop_timeout: Duration::from_secs(10),
        }
    }

    /// The capabilities an engine must have to honour this spec.
    pub fn required_capabilities(&self) -> Vec<CapabilityName> {
        let mut required = vec![
            CapabilityName::Rootless,
            CapabilityName::CpuLimit,
            CapabilityName::MemoryLimit,
            CapabilityName::PidsLimit,
        ];
        if self.security.read_only_rootfs {
            required.push(CapabilityName::ReadOnlyRootfs);
        }
        if self.networks.iter().any(|n| !n.aliases.is_empty()) {
            required.push(CapabilityName::NetworkAliases);
        }
        required
    }

    /// Checks shared by every adapter, run before anything is created.
    pub fn validate(&self) -> Result<(), EngineError> {
        if self.argv.iter().any(|a| a.contains('\0')) {
            return Err(bad("argv: NUL byte"));
        }
        if self.skip_entrypoint && self.argv.first().is_none_or(String::is_empty) {
            return Err(bad("argv: a program is required without the entry point"));
        }
        for (key, value) in &self.env {
            let key_ok = key.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            if !key_ok || value.contains('\0') {
                return Err(bad("env: expected NAME=value, NAME in A-Z a-z 0-9 _"));
            }
        }
        if let Some(dir) = &self.workdir {
            check_path("workdir", dir)?;
        }
        if let Some(user) = &self.security.user {
            let ok = user.split(':').count() <= 2
                && user.split(':').all(|part| {
                    (1..=64).contains(&part.len())
                        && !part.starts_with('-')
                        && part
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
                });
            if !ok {
                return Err(bad("user: expected user[:group]"));
            }
        }
        let mut targets = Vec::new();
        for mount in &self.mounts {
            let target = match mount {
                Mount::Bind { source, target, .. } => {
                    check_bind_source(source)?;
                    target
                }
                Mount::Volume { target, .. } => target,
                Mount::Tmpfs { target, size_bytes } => {
                    if *size_bytes == 0 {
                        return Err(bad("tmpfs: a size is required"));
                    }
                    target
                }
            };
            check_path("mount target", target)?;
            if target == "/" || under_any(target, &["/proc", "/sys", "/dev"]) {
                return Err(bad("mount target: reserved path"));
            }
            if targets.contains(&target) {
                return Err(bad("mount target: used twice"));
            }
            targets.push(target);
        }
        let mut names: Vec<_> = self.networks.iter().map(|n| &n.network).collect();
        names.sort_unstable();
        names.dedup();
        if names.len() != self.networks.len() {
            return Err(bad("networks: same network twice"));
        }
        Ok(())
    }
}

fn bad(message: &str) -> EngineError {
    EngineError::InvalidSpec(message.to_string())
}

fn under_any(path: &str, roots: &[&str]) -> bool {
    roots
        .iter()
        .any(|root| std::path::Path::new(path).starts_with(root))
}

/// An absolute, normalised path without the characters that mount option lists give a
/// meaning to.
fn check_path(what: &str, path: &str) -> Result<(), EngineError> {
    let ok = path.starts_with('/')
        && path.len() <= 4096
        && !path.contains([',', ':', '"', '\\'])
        && !path.chars().any(char::is_control)
        && (path == "/"
            || path[1..]
                .split('/')
                .all(|part| !matches!(part, "" | "." | "..")));
    if ok {
        Ok(())
    } else {
        Err(EngineError::InvalidSpec(format!(
            "{what}: expected an absolute, normalised path without , : \" \\"
        )))
    }
}

/// A bind source must not give access to the system's runtime state, where engine sockets
/// live. Adapters call this again on the resolved path, so a symbolic link does not help.
pub(crate) fn check_bind_source(source: &str) -> Result<(), EngineError> {
    check_path("bind source", source)?;
    let reserved = ["/proc", "/sys", "/dev", "/run", "/var/run"];
    let parent_of_reserved = matches!(source, "/" | "/var");
    if parent_of_reserved || under_any(source, &reserved) || source.ends_with(".sock") {
        return Err(bad(
            "bind source: system runtime paths and sockets are refused",
        ));
    }
    Ok(())
}

/// Limits that several containers share, whatever each one is allowed. It shares nothing else
/// between them: no network, no namespace.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupSpec {
    pub name: GroupName,
    pub labels: Labels,
    cpus: f64,
    memory_bytes: u64,
}

impl GroupSpec {
    /// The values a container may have ([`ResourceLimits::new`]).
    pub fn new(
        name: GroupName,
        labels: Labels,
        cpus: f64,
        memory_bytes: u64,
    ) -> Result<Self, EngineError> {
        ResourceLimits::new(cpus, memory_bytes, 1)?;
        Ok(Self {
            name,
            labels,
            cpus,
            memory_bytes,
        })
    }

    pub fn cpus(&self) -> f64 {
        self.cpus
    }

    pub fn memory_bytes(&self) -> u64 {
        self.memory_bytes
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkSpec {
    pub name: NetworkName,
    pub labels: Labels,
    /// No route to the outside.
    pub internal: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeSpec {
    pub name: VolumeName,
    pub labels: Labels,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RemoveOpts {
    /// Remove the container even if it runs.
    pub force: bool,
    /// Also remove the anonymous volumes that only this container used.
    pub anonymous_volumes: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogQuery {
    tail: u32,
    pub since: Option<Timestamp>,
}

impl LogQuery {
    /// The last `tail` lines, capped at [`MAX_LOG_TAIL`].
    pub fn tail(tail: u32) -> Self {
        Self {
            tail: tail.min(MAX_LOG_TAIL),
            since: None,
        }
    }

    pub fn lines(&self) -> usize {
        self.tail as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ObjectKind;

    fn spec() -> ContainerSpec {
        ContainerSpec::new(
            ContainerName::new("ws-demo-web").unwrap(),
            ImageRef::new("localhost/app").unwrap(),
            Labels::new(ObjectKind::Workspace, "dev").unwrap(),
            ResourceLimits::new(1.0, 64 << 20, 64).unwrap(),
        )
    }

    fn bind(source: &str) -> ContainerSpec {
        let mut s = spec();
        s.mounts.push(Mount::Bind {
            source: source.into(),
            target: "/src".into(),
            read_only: true,
        });
        s
    }

    #[test]
    fn defaults_are_the_secure_ones() {
        let s = spec();
        assert!(s.security.read_only_rootfs);
        assert!(s.security.cap_add.is_empty() && s.networks.is_empty() && s.env.is_empty());
        assert_eq!(s.validate(), Ok(()));
        assert!(s
            .required_capabilities()
            .contains(&CapabilityName::Rootless));
    }

    #[test]
    fn limits_cannot_be_unlimited() {
        for (cpus, mem, pids) in [
            (0.0, 64 << 20, 1),
            (-1.0, 64 << 20, 1),
            (f64::NAN, 64 << 20, 1),
            (f64::INFINITY, 64 << 20, 1),
            (1.0, 0, 1),
            (1.0, u64::MAX, 1),
            (1.0, 64 << 20, 0),
            (1.0, 64 << 20, u32::MAX),
        ] {
            assert!(ResourceLimits::new(cpus, mem, pids).is_err());
        }
    }

    #[test]
    fn declared_limits_replace_the_environment_values_one_by_one() {
        let environment = ResourceLimits::new(1.0, 512 << 20, 256).unwrap();
        let none = DeclaredLimits::default();
        assert_eq!(environment.with_declared(&none), Ok(environment));
        let declared = DeclaredLimits {
            cpus: Some(2.0),
            pids: Some(100),
            ..none
        };
        assert_eq!(
            environment.with_declared(&declared),
            ResourceLimits::new(2.0, 512 << 20, 100)
        );
        for bad in [
            DeclaredLimits {
                cpus: Some(f64::NAN),
                ..none
            },
            DeclaredLimits {
                memory_bytes: Some(0),
                ..none
            },
            DeclaredLimits {
                pids: Some(0),
                ..none
            },
        ] {
            assert!(environment.with_declared(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn engine_sockets_and_system_paths_cannot_be_bound() {
        for bad in [
            "/",
            "/var",
            "/run",
            "/run/user/1000",
            "/var/run/engine.sock",
            "/srv/engine.sock",
            "/proc/1",
            "/dev",
            "/srv/../run",
            "/srv//x",
            "relative",
            "/srv/a,readonly=false",
            "/srv/a:rw",
            "/srv/a\nb",
        ] {
            assert!(bind(bad).validate().is_err(), "{bad:?}");
        }
        assert_eq!(bind("/srv/project").validate(), Ok(()));
        assert_eq!(bind("/runner/x").validate(), Ok(()));
    }

    #[test]
    fn mount_targets_are_checked() {
        for bad in ["/", "/proc", "/sys/fs", "/dev/shm", "x", "/a,b"] {
            let mut s = spec();
            s.mounts.push(Mount::Tmpfs {
                target: bad.into(),
                size_bytes: 1,
            });
            assert!(s.validate().is_err(), "{bad:?}");
        }
        let mut twice = bind("/srv/a");
        twice.mounts.push(twice.mounts[0].clone());
        assert!(twice.validate().is_err());
        let mut unsized_tmpfs = spec();
        unsized_tmpfs.mounts.push(Mount::Tmpfs {
            target: "/tmp".into(),
            size_bytes: 0,
        });
        assert!(unsized_tmpfs.validate().is_err());
    }

    #[test]
    fn env_user_workdir_argv_and_networks_are_checked() {
        for key in ["", "A=B", "1A", "A*", "A B"] {
            let mut s = spec();
            s.env.insert(key.into(), "x".into());
            assert!(s.validate().is_err(), "{key:?}");
        }
        for user in ["", "a:b:c", "-u", "a b", "root:"] {
            let mut s = spec();
            s.security.user = Some(user.into());
            assert!(s.validate().is_err(), "{user:?}");
        }
        let mut s = spec();
        s.security.user = Some("1000:1000".into());
        s.workdir = Some("/app".into());
        s.env.insert("A_1".into(), "multi\nline".into());
        assert_eq!(s.validate(), Ok(()));
        s.argv = vec!["a\0".into()];
        assert!(s.validate().is_err());

        let mut s = spec();
        let net = NetworkAttachment {
            network: NetworkName::new("edge").unwrap(),
            aliases: vec![DnsLabel::new("ws-demo-web").unwrap()],
        };
        s.networks = vec![net.clone()];
        assert!(s
            .required_capabilities()
            .contains(&CapabilityName::NetworkAliases));
        s.networks.push(net);
        assert!(s.validate().is_err());
    }

    #[test]
    fn log_tail_is_capped() {
        assert_eq!(LogQuery::tail(u32::MAX).lines(), 5000);
        assert_eq!(LogQuery::tail(10).lines(), 10);
    }
}
