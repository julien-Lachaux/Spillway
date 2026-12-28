//! The container engine abstraction (`specs/spec-container-engine.md`).
//!
//! Callers depend on [`ContainerEngine`] and on engine-neutral types; only the code that
//! builds the engine from the configuration names an adapter. Compatibility is judged on
//! [`Capabilities`], never on the engine kind.
//!
//! - [`agent`]: the container of a containerised agent.
//! - [`application`]: the containers an isolated project declares for a workspace.
//! - [`gateway`]: the only way out of an isolated container.
//! - [`instance`]: the application a runner starts for a project's end-to-end tests.
//! - [`posture`]: the security audit of containers that a project command started.
//! - [`workspace`]: which objects belong to a workspace, their audit, cleanup, stats, logs.
//! - `podman` (feature `podman`): the only module that knows Podman.
//! - `testing` (feature `testing`): `FakeEngine` and the conformance suite.

pub mod agent;
pub mod application;
mod capabilities;
mod engine;
mod error;
pub mod gateway;
pub mod instance;
mod labels;
mod names;
mod observed;
pub mod posture;
mod sanitize;
mod selector;
mod spec;
mod timestamp;
pub mod workspace;

#[cfg(feature = "podman")]
pub mod podman;
#[cfg(feature = "testing")]
pub mod testing;

pub use capabilities::{
    satisfies, Capabilities, CapabilityName, EngineKind, Isolation, LabelSupport, LimitSupport,
};
pub use engine::ContainerEngine;
pub use error::EngineError;
pub use labels::{
    Labels, ObjectKind, LABEL_ENVIRONMENT, LABEL_KIND, LABEL_PROJECT, LABEL_RUN, LABEL_WORKSPACE,
};
pub use names::{
    ContainerId, ContainerName, DnsLabel, GroupName, ImageId, ImageRef, NetworkName, VolumeName,
    WorkspaceNames, MAX_SLUG_LEN,
};
pub use observed::{
    ContainerInfo, ContainerPosture, ContainerState, ContainerStats, EngineCheck, ExitOutcome,
    LogLine, NetworkInfo, ObservedLimits, ObservedMount, PublishedPort, Removed, VolumeInfo,
};
pub use sanitize::{clean_text, MAX_LOG_LINE_CHARS};
pub use selector::{NameRule, Selector};
pub use spec::{
    AddedCapability, ContainerSpec, DeclaredLimits, GroupSpec, LogQuery, Mount, NetworkAttachment,
    NetworkSpec, PullPolicy, RemoveOpts, ResourceLimits, Security, VolumeSpec, MAX_LOG_TAIL,
};
pub use timestamp::Timestamp;
