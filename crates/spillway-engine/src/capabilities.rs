//! What an engine is and can do. Callers never guess from the engine kind.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

/// Static identity of an engine. The values are defined by the adapters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EngineKind(&'static str);

impl EngineKind {
    pub const fn new(name: &'static str) -> Self {
        Self(name)
    }

    pub fn as_str(self) -> &'static str {
        self.0
    }
}

/// How root inside a container is kept away from root on the environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Isolation {
    UserNamespace,
    Rootful,
    Vm,
}

/// Limits the engine really enforces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LimitSupport {
    pub cpu: bool,
    pub memory: bool,
    pub pids: bool,
}

/// Object types that can carry labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LabelSupport {
    pub containers: bool,
    pub networks: bool,
    pub volumes: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capabilities {
    pub kind: EngineKind,
    pub version: String,
    pub api_version: Option<String>,
    /// The engine runs without root privileges.
    pub rootless: bool,
    pub isolation: Isolation,
    pub cgroup_version: Option<u8>,
    pub limits: LimitSupport,
    /// DNS aliases on a named network.
    pub network_aliases: bool,
    pub labels: LabelSupport,
    pub read_only_rootfs: bool,
    pub stats: bool,
    pub log_timestamps: bool,
    /// Engine-specific facts, for display only: no code outside the adapter branches on them.
    pub details: BTreeMap<String, String>,
}

/// Engine-neutral capability names, shared with `container.requires` of the project definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CapabilityName {
    Rootless,
    CpuLimit,
    MemoryLimit,
    PidsLimit,
    NetworkAliases,
    ReadOnlyRootfs,
    Stats,
    LogTimestamps,
}

impl CapabilityName {
    pub const ALL: [Self; 8] = [
        Self::Rootless,
        Self::CpuLimit,
        Self::MemoryLimit,
        Self::PidsLimit,
        Self::NetworkAliases,
        Self::ReadOnlyRootfs,
        Self::Stats,
        Self::LogTimestamps,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rootless => "rootless",
            Self::CpuLimit => "cpu-limit",
            Self::MemoryLimit => "memory-limit",
            Self::PidsLimit => "pids-limit",
            Self::NetworkAliases => "network-aliases",
            Self::ReadOnlyRootfs => "read-only-rootfs",
            Self::Stats => "stats",
            Self::LogTimestamps => "log-timestamps",
        }
    }
}

impl fmt::Display for CapabilityName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for CapabilityName {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|c| c.as_str() == text)
            .ok_or_else(|| "unknown capability name".to_string())
    }
}

impl Capabilities {
    pub fn has(&self, name: CapabilityName) -> bool {
        match name {
            CapabilityName::Rootless => self.rootless,
            CapabilityName::CpuLimit => self.limits.cpu,
            CapabilityName::MemoryLimit => self.limits.memory,
            CapabilityName::PidsLimit => self.limits.pids,
            CapabilityName::NetworkAliases => self.network_aliases,
            CapabilityName::ReadOnlyRootfs => self.read_only_rootfs,
            CapabilityName::Stats => self.stats,
            CapabilityName::LogTimestamps => self.log_timestamps,
        }
    }
}

/// Whether the engine offers every required capability; otherwise the missing ones, sorted,
/// each named once.
pub fn satisfies(
    capabilities: &Capabilities,
    required: &[CapabilityName],
) -> Result<(), Vec<CapabilityName>> {
    let mut missing: Vec<_> = required
        .iter()
        .copied()
        .filter(|name| !capabilities.has(*name))
        .collect();
    missing.sort_unstable();
    missing.dedup();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(missing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none() -> Capabilities {
        Capabilities {
            kind: EngineKind::new("test"),
            version: "1".into(),
            api_version: None,
            rootless: false,
            isolation: Isolation::Rootful,
            cgroup_version: None,
            limits: LimitSupport::default(),
            network_aliases: false,
            labels: LabelSupport::default(),
            read_only_rootfs: false,
            stats: false,
            log_timestamps: false,
            details: BTreeMap::new(),
        }
    }

    #[test]
    fn names_round_trip_and_unknown_ones_are_refused() {
        for name in CapabilityName::ALL {
            assert_eq!(name.as_str().parse(), Ok(name));
        }
        assert!("podman".parse::<CapabilityName>().is_err());
        assert!("Rootless".parse::<CapabilityName>().is_err());
    }

    #[test]
    fn each_name_reads_its_own_field() {
        type Set = fn(&mut Capabilities);
        let setters: [(CapabilityName, Set); 8] = [
            (CapabilityName::Rootless, |c| c.rootless = true),
            (CapabilityName::CpuLimit, |c| c.limits.cpu = true),
            (CapabilityName::MemoryLimit, |c| c.limits.memory = true),
            (CapabilityName::PidsLimit, |c| c.limits.pids = true),
            (CapabilityName::NetworkAliases, |c| c.network_aliases = true),
            (CapabilityName::ReadOnlyRootfs, |c| {
                c.read_only_rootfs = true
            }),
            (CapabilityName::Stats, |c| c.stats = true),
            (CapabilityName::LogTimestamps, |c| c.log_timestamps = true),
        ];
        for (name, set) in setters {
            let mut caps = none();
            set(&mut caps);
            for other in CapabilityName::ALL {
                assert_eq!(caps.has(other), other == name, "{name} / {other}");
            }
        }
    }

    #[test]
    fn missing_capabilities_are_named_once() {
        let mut caps = none();
        assert_eq!(satisfies(&caps, &[]), Ok(()));
        caps.stats = true;
        assert_eq!(satisfies(&caps, &[CapabilityName::Stats]), Ok(()));
        assert_eq!(
            satisfies(
                &caps,
                &[
                    CapabilityName::PidsLimit,
                    CapabilityName::Stats,
                    CapabilityName::Rootless,
                    CapabilityName::PidsLimit,
                ]
            ),
            Err(vec![CapabilityName::Rootless, CapabilityName::PidsLimit])
        );
    }
}
