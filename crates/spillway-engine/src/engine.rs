//! The trait every engine implements.

use std::time::Duration;

use async_trait::async_trait;

use crate::{
    Capabilities, ContainerId, ContainerInfo, ContainerPosture, ContainerSpec, ContainerStats,
    DnsLabel, EngineCheck, EngineError, EngineKind, ExitOutcome, GroupName, GroupSpec, ImageId,
    ImageRef, LogLine, LogQuery, NetworkInfo, NetworkName, NetworkSpec, PullPolicy, RemoveOpts,
    Removed, Selector, VolumeInfo, VolumeName, VolumeSpec,
};

/// One container engine on one environment.
#[async_trait]
pub trait ContainerEngine: Send + Sync {
    fn kind(&self) -> EngineKind;

    async fn capabilities(&self) -> Result<Capabilities, EngineError>;

    /// The `environment.check` entries owned by the engine. An unreachable engine is a failed
    /// entry, not an error.
    async fn check(&self) -> Result<Vec<EngineCheck>, EngineError>;

    /// Make sure the image is present. The only operation that may contact a registry.
    async fn ensure_image(
        &self,
        image: &ImageRef,
        policy: PullPolicy,
    ) -> Result<ImageId, EngineError>;

    /// Create a container without starting it. The image must be present. A missing capability
    /// or an invalid spec is refused before anything is created.
    async fn create(&self, spec: &ContainerSpec) -> Result<ContainerId, EngineError>;

    /// Starting a running container is a success.
    async fn start(&self, id: &ContainerId) -> Result<(), EngineError>;

    /// Ask the container to stop, and kill it after `grace`. Stopping a container that does not
    /// run is a success.
    async fn stop(&self, id: &ContainerId, grace: Duration) -> Result<(), EngineError>;

    /// Take away the restart policy of a container, running or not: from then on the engine
    /// never starts it by itself.
    async fn disable_restart(&self, id: &ContainerId) -> Result<(), EngineError>;

    async fn remove(&self, id: &ContainerId, opts: RemoveOpts) -> Result<Removed, EngineError>;

    /// Wait for the end of the container. On [`ExitOutcome::TimedOut`] it still runs: the caller
    /// decides to stop it.
    async fn wait(
        &self,
        id: &ContainerId,
        timeout: Option<Duration>,
    ) -> Result<ExitOutcome, EngineError>;

    /// Containers in any state.
    async fn list_containers(&self, sel: &Selector) -> Result<Vec<ContainerInfo>, EngineError>;

    async fn inspect(&self, id: &ContainerId) -> Result<ContainerPosture, EngineError>;

    /// Stats of exactly these containers; no id, no result.
    async fn stats(&self, ids: &[ContainerId]) -> Result<Vec<ContainerStats>, EngineError>;

    /// Lines of both output streams, oldest first.
    async fn logs(&self, id: &ContainerId, query: &LogQuery) -> Result<Vec<LogLine>, EngineError>;

    /// Create the network unless it exists.
    async fn ensure_network(&self, spec: &NetworkSpec) -> Result<NetworkName, EngineError>;

    /// Attach a container that already has at least one network to another one.
    async fn connect(
        &self,
        id: &ContainerId,
        net: &NetworkName,
        aliases: &[DnsLabel],
    ) -> Result<(), EngineError>;

    async fn list_networks(&self, sel: &Selector) -> Result<Vec<NetworkInfo>, EngineError>;

    /// Never forced: a network in use is a [`EngineError::Conflict`].
    async fn remove_network(&self, name: &NetworkName) -> Result<Removed, EngineError>;

    /// Create a group of containers with limits of its own. One that exists is a
    /// [`EngineError::Conflict`]: its limits are not known to be these.
    async fn create_group(&self, spec: &GroupSpec) -> Result<(), EngineError>;

    /// Never forced: a group whose containers run is a [`EngineError::Conflict`].
    async fn remove_group(&self, name: &GroupName) -> Result<Removed, EngineError>;

    /// Create the volume unless it exists.
    async fn ensure_volume(&self, spec: &VolumeSpec) -> Result<VolumeName, EngineError>;

    async fn list_volumes(&self, sel: &Selector) -> Result<Vec<VolumeInfo>, EngineError>;

    /// Never forced: a volume in use is a [`EngineError::Conflict`].
    async fn remove_volume(&self, name: &VolumeName) -> Result<Removed, EngineError>;
}
