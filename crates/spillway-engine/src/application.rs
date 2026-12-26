//! The application of an isolated project's workspace: the containers the project declares,
//! created by Spillway itself (`specs/spec-hostile-agent.md`, step 3). What an agent wrote runs
//! in them, so they are given nothing but the worktree and volumes of the workspace, on a network
//! of their own without a route to the outside. Engine-neutral: no adapter is named here.
//!
//! One more container, the front, is on that network and on the shared one: it bears the name the
//! proxy knows and forwards to the container that serves. No container of the project is ever on
//! the shared network.

use std::collections::BTreeMap;
use std::path::Path;

use crate::agent::{worktree_mounts, WORKTREE_DIR};
use crate::workspace::{self, Scope};
use crate::{
    gateway, AddedCapability, ContainerEngine, ContainerName, ContainerSpec, DnsLabel, EngineError,
    GroupName, GroupSpec, ImageRef, Labels, Mount, NetworkAttachment, NetworkName, NetworkSpec,
    ObjectKind, PullPolicy, RemoveOpts, ResourceLimits, VolumeName, VolumeSpec, WorkspaceNames,
    LABEL_PROJECT, LABEL_WORKSPACE,
};

/// Where the front listens: it has no right to a lower port.
pub const FRONT_PORT: u16 = 8080;
const TMPFS_BYTES: u64 = 64 << 20;

/// One container of the project. Nothing here can name a path of the environment.
#[derive(Debug, Clone)]
pub struct Service {
    /// The others reach it by this name.
    pub name: DnsLabel,
    /// Pinned by digest.
    pub image: ImageRef,
    /// Given to the entry point of the image; empty: the image's own command.
    pub argv: Vec<String>,
    pub env: BTreeMap<String, String>,
    /// The worktree in [`WORKTREE_DIR`], read-only when `true`.
    pub worktree: Option<bool>,
    /// The name of a volume of the workspace, and its folder in the container.
    pub volumes: BTreeMap<DnsLabel, String>,
    pub tmpfs: Vec<String>,
    pub user: Option<String>,
    pub capabilities: Vec<AddedCapability>,
}

/// What the front is made of.
#[derive(Debug, Clone)]
pub struct Front<'a> {
    /// Pinned by digest.
    pub image: ImageRef,
    /// The `spillway-env` program, absolute.
    pub program: &'a Path,
    /// The shared network, where the proxy is.
    pub edge: &'a NetworkName,
}

#[derive(Debug, Clone)]
pub struct Application<'a> {
    pub workspace: &'a WorkspaceNames,
    pub environment: &'a str,
    pub project: &'a str,
    /// The workspace's Git worktree, absolute, as Git created it.
    pub worktree: &'a Path,
    /// The container that answers to the URL, and the port it listens on.
    pub serving: (Service, u16),
    pub others: Vec<Service>,
    /// Of each container.
    pub resources: ResourceLimits,
    /// CPUs and memory of all the containers of the project together: an agent chooses how many
    /// there are.
    pub ceiling: (f64, u64),
    pub front: Front<'a>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ApplicationPlan {
    pub network: NetworkSpec,
    /// Every container of the project is in it, and the front is not.
    pub group: GroupSpec,
    pub volumes: Vec<VolumeSpec>,
    /// In the order they start: the one that serves is the last.
    pub containers: Vec<ContainerSpec>,
    pub front: ContainerSpec,
}

/// `_` is in no slug and in no declared name, so these names are never those of another workspace.
fn object(workspace: &WorkspaceNames, name: &str) -> String {
    format!("{}_{name}", workspace.prefix())
}

/// Everything the application is made of, or why it is refused.
pub fn plan(application: Application<'_>) -> Result<ApplicationPlan, EngineError> {
    let Application {
        workspace,
        environment,
        project,
        worktree,
        serving: (serving, port),
        others,
        resources,
        ceiling: (cpus, memory_bytes),
        front,
    } = application;
    let labels = Labels::new(ObjectKind::Workspace, environment)?
        .with(LABEL_PROJECT, project)?
        .with(LABEL_WORKSPACE, workspace.slug())?;
    let inside = inside(workspace)?;
    let group = GroupSpec::new(limits(workspace)?, labels.clone(), cpus, memory_bytes)?;
    // The front looks for this one on the shared network too: the prefix is the workspace's, which
    // the audit lets nobody else take. The declared name is not in it.
    let app = object(workspace, "app");

    let mut volumes = BTreeMap::new();
    let mut containers = Vec::new();
    let named = others
        .into_iter()
        .map(|service| (format!("{app}_{}", service.name), service))
        .collect::<Vec<_>>();
    for (name, service) in named.into_iter().chain([(app.clone(), serving)]) {
        gateway::pinned(service.name.as_str(), &service.image)?;
        let mut spec = ContainerSpec::new(
            ContainerName::new(name)?,
            service.image,
            labels.clone(),
            resources,
        );
        spec.group = Some(group.name.clone());
        spec.argv = service.argv;
        spec.env = service.env;
        spec.security.user = service.user;
        spec.security.cap_add = service.capabilities;
        if let Some(read_only) = service.worktree {
            spec.mounts = worktree_mounts(worktree, read_only)?;
            spec.workdir = Some(WORKTREE_DIR.into());
        }
        for (volume, target) in service.volumes {
            let name = VolumeName::new(object(workspace, &format!("data_{volume}")))?;
            volumes.insert(
                name.clone(),
                VolumeSpec {
                    name: name.clone(),
                    labels: labels.clone(),
                },
            );
            spec.mounts.push(Mount::Volume {
                name,
                target,
                read_only: false,
            });
        }
        for target in service.tmpfs {
            spec.mounts.push(Mount::Tmpfs {
                target,
                size_bytes: TMPFS_BYTES,
            });
        }
        spec.networks = vec![NetworkAttachment {
            network: inside.clone(),
            aliases: vec![service.name],
        }];
        spec.validate()?;
        containers.push(spec);
    }

    let alias = workspace.web_alias();
    let mut entry = gateway::program_container(
        ContainerName::new(alias.as_str())?,
        front.image,
        front.program,
        &["forward", &format!("{app}:{port}")],
        labels.clone(),
    )?;
    entry.networks = vec![
        NetworkAttachment {
            network: inside.clone(),
            aliases: Vec::new(),
        },
        NetworkAttachment {
            network: front.edge.clone(),
            aliases: vec![alias],
        },
    ];
    entry.validate()?;
    Ok(ApplicationPlan {
        network: NetworkSpec {
            name: inside,
            labels,
            internal: true,
        },
        group,
        volumes: volumes.into_values().collect(),
        containers,
        front: entry,
    })
}

fn inside(workspace: &WorkspaceNames) -> Result<NetworkName, EngineError> {
    NetworkName::new(object(workspace, "inside"))
}

/// Not the name of a container: for an engine, both can be of one kind.
fn limits(workspace: &WorkspaceNames) -> Result<GroupName, EngineError> {
    GroupName::new(object(workspace, "limits"))
}

/// Remove what is left of the application once the containers of the workspace are gone, and is
/// not among the objects of a workspace.
pub async fn remove_group(
    engine: &dyn ContainerEngine,
    workspace: &WorkspaceNames,
) -> Result<(), EngineError> {
    engine.remove_group(&limits(workspace)?).await.map(|_| ())
}

/// Remove the containers of the workspace and the application's network. Its volumes stay.
pub async fn remove(
    engine: &dyn ContainerEngine,
    scope: &Scope,
    workspace: &WorkspaceNames,
) -> Result<(), EngineError> {
    clear(engine, scope, &inside(workspace)?, &limits(workspace)?).await
}

async fn clear(
    engine: &dyn ContainerEngine,
    scope: &Scope,
    network: &NetworkName,
    group: &GroupName,
) -> Result<(), EngineError> {
    let opts = RemoveOpts {
        force: true,
        anonymous_volumes: true,
    };
    for container in workspace::containers(engine, scope).await? {
        engine.remove(&container.id, opts).await?;
    }
    engine.remove_group(group).await?;
    match engine.remove_network(network).await {
        Ok(_) | Err(EngineError::NotFound(_)) => Ok(()),
        Err(error) => Err(error),
    }
}

/// Replace the application: the containers of the workspace are removed, its volumes stay. The
/// images must already be on the environment: no registry is contacted. After an error, what was
/// started stays, for its logs to be read.
pub async fn start(
    engine: &dyn ContainerEngine,
    scope: &Scope,
    plan: &ApplicationPlan,
) -> Result<(), EngineError> {
    for spec in plan.containers.iter().chain([&plan.front]) {
        engine.ensure_image(&spec.image, PullPolicy::Never).await?;
    }
    // The network too: one that exists is taken as it is by `ensure_network`, and may have a route
    // to the outside.
    clear(engine, scope, &plan.network.name, &plan.group.name).await?;
    engine.create_group(&plan.group).await?;
    engine.ensure_network(&plan.network).await?;
    for volume in &plan.volumes {
        engine.ensure_volume(volume).await?;
    }
    for spec in &plan.containers {
        let id = engine.create(spec).await?;
        engine.start(&id).await?;
    }
    gateway::start(engine, &plan.front).await?;
    Ok(())
}
