//! The security baseline (spec section 9) applied to a container that a project command
//! started. Pure functions; [`crate::workspace::audit`] runs them on a workspace.

use std::fmt;

use crate::{AddedCapability, ContainerPosture};

/// Error code of a workspace whose containers break the baseline.
pub const POSTURE_VIOLATION: &str = "posture_violation";

/// A broken criterion. Any violation fails the workspace; none is a warning.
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
    PublishedPorts(Vec<String>),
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
            | Self::PublishedPorts(_) => 5,
            Self::NotInspectable(_) => 8,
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
            Self::PublishedPorts(ports) => write!(f, "published ports: {}", ports.join(", ")),
            Self::NotInspectable(why) => write!(f, "cannot be inspected: {why}"),
        }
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
/// whose network this one may join.
pub fn audit(posture: &ContainerPosture, siblings: &[&str]) -> Vec<Violation> {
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
        !posture.published_ports.is_empty(),
        Violation::PublishedPorts(posture.published_ports.clone()),
    );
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

    #[test]
    fn a_safe_container_has_nothing_to_report() {
        assert_eq!(audit(&safe(), &[]), []);
        assert_eq!(advisories(&safe()), []);
    }

    #[test]
    fn each_broken_criterion_is_reported_alone() {
        type Break = fn(&mut ContainerPosture);
        let cases: [(Break, Violation, u8); 11] = [
            (
                |p| p.engine_socket_mounted = true,
                Violation::EngineSocketMounted,
                2,
            ),
            (|p| p.privileged = true, Violation::Privileged, 3),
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
                |p| p.published_ports = vec!["80/tcp".into()],
                Violation::PublishedPorts(vec!["80/tcp".into()]),
                5,
            ),
        ];
        for (break_it, expected, criterion) in cases {
            let mut posture = safe();
            break_it(&mut posture);
            assert_eq!(expected.criterion(), criterion);
            assert!(!expected.to_string().is_empty());
            assert_eq!(audit(&posture, &[]), [expected]);
        }
    }

    #[test]
    fn the_engine_default_capability_set_is_not_accepted() {
        let mut posture = safe();
        posture.effective_capabilities = vec!["CAP_CHOWN".into(), "CAP_SYS_CHROOT".into()];
        assert_eq!(
            audit(&posture, &[]),
            [Violation::CapabilitiesNotAllowed(vec![
                "CAP_SYS_CHROOT".into()
            ])]
        );
        posture.effective_capabilities = vec!["CAP_CHOWN".into(), "CAP_SETUID".into()];
        assert_eq!(audit(&posture, &[]), []);
    }

    #[test]
    fn a_joined_network_must_belong_to_the_workspace() {
        let mut posture = safe();
        posture.joined_container = Some("abc".into());
        assert_eq!(audit(&posture, &["abc"]), []);
        assert_eq!(
            audit(&posture, &["def"]),
            [Violation::ForeignContainerNetwork]
        );
    }

    #[test]
    fn criterion_six_only_advises() {
        let mut posture = safe();
        posture.read_only_rootfs = false;
        posture.writable_binds = vec!["/srv/x".into()];
        posture.swap_beyond_memory = true;
        assert_eq!(audit(&posture, &[]), []);
        assert_eq!(advisories(&posture).len(), 3);
    }
}
