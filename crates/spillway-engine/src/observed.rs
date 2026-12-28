//! What an engine reports, already validated and engine-neutral.

use std::collections::BTreeMap;
use std::fmt;
use std::net::IpAddr;
use std::path::PathBuf;

use serde::Serialize;

use crate::{ContainerId, ContainerName, NetworkName, Timestamp, VolumeName};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ContainerState {
    Created,
    Running,
    Exited,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerInfo {
    pub id: ContainerId,
    pub name: ContainerName,
    pub labels: BTreeMap<String, String>,
    pub state: ContainerState,
    pub networks: Vec<String>,
    pub created_at: Option<Timestamp>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkInfo {
    pub name: NetworkName,
    pub labels: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeInfo {
    pub name: VolumeName,
    pub labels: BTreeMap<String, String>,
}

/// `None`: no limit.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ObservedLimits {
    pub cpus: Option<f64>,
    pub memory_bytes: Option<u64>,
    pub pids: Option<u64>,
}

/// Something of the environment that a container mounts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObservedMount {
    /// A folder or file of the environment. `paths`: as given to the engine, then with its
    /// symbolic links followed when that leads elsewhere. Each of them is judged.
    Path { paths: Vec<PathBuf>, writable: bool },
    /// A volume of the engine, with its own labels.
    Volume {
        name: String,
        labels: BTreeMap<String, String>,
        /// Options of the volume that Spillway does not know.
        unknown_options: Vec<String>,
        writable: bool,
    },
}

/// A port of a container that programs outside its networks can reach through the environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishedPort {
    /// The port in the container, as the engine names it (`80/tcp`).
    pub container: String,
    /// The address of the environment it is published on. `None`: all of them, or one that the
    /// adapter cannot read.
    pub address: Option<IpAddr>,
    /// The port of the environment. `None`: chosen by the engine, or not readable.
    pub port: Option<u16>,
}

impl fmt::Display for PublishedPort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let port = self.port.map_or("any port".into(), |p| format!("port {p}"));
        match self.address {
            Some(address) => write!(f, "{} on {address}, {port}", self.container),
            None => write!(f, "{} on any address, {port}", self.container),
        }
    }
}

/// The security-relevant state of a container, whoever created it. Judged by
/// [`crate::posture::audit`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ContainerPosture {
    pub privileged: bool,
    /// The engine would start the container again by itself: it has a restart policy, or one
    /// that the adapter does not know.
    pub restarts: bool,
    pub shares_environment_network: bool,
    /// Other namespaces of the environment the container is in (`pid`, `ipc`, `uts`).
    pub environment_namespaces: Vec<String>,
    /// Identifier of the container whose network namespace this one joined.
    pub joined_container: Option<String>,
    /// Identifiers of the containers whose other namespaces (`pid`, `ipc`, `uts`) it joined.
    pub joined_namespaces: Vec<String>,
    /// Capabilities asked for on top of the engine's default set. One that is part of that set
    /// may not be listed here, only in `effective_capabilities`.
    pub capabilities_added: Vec<String>,
    /// Every capability the container holds, the engine's default set included.
    pub effective_capabilities: Vec<String>,
    pub no_new_privileges: bool,
    pub read_only_rootfs: bool,
    pub limits: ObservedLimits,
    /// The container may use swap on top of its memory limit.
    pub swap_beyond_memory: bool,
    pub devices: Vec<String>,
    pub published_ports: Vec<PublishedPort>,
    pub writable_binds: Vec<String>,
    pub engine_socket_mounted: bool,
    /// Where the engine keeps its images and volumes is mounted, or a part of it that is not one
    /// volume.
    pub engine_storage_mounted: bool,
    pub mounts: Vec<ObservedMount>,
    /// The names this container answers to on its networks, besides its own.
    pub network_names: Vec<String>,
}

/// The fields of `workspace.stats` in the `spillway-env` contract.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ContainerStats {
    pub name: ContainerName,
    pub cpu_percent: f64,
    pub mem_bytes: u64,
    pub mem_limit_bytes: u64,
    pub pids: u64,
}

/// One line of `workspace.logs`, without control characters and capped in length.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogLine {
    pub container: ContainerName,
    pub time: Timestamp,
    pub text: String,
}

/// How a container ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitOutcome {
    Exited(i32),
    /// Still running when the caller's time limit was reached. It is not stopped.
    TimedOut,
    /// Ended by a termination signal: stopped or cancelled.
    Killed,
    OomKilled,
}

/// Result of a removal. An object already gone is a success.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removed {
    Removed,
    NotFound,
}

/// One entry of `environment.check`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EngineCheck {
    pub id: String,
    pub ok: bool,
    pub message: String,
}
