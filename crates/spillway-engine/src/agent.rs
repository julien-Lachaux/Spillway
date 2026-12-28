//! The container of a containerised agent (`agents.isolation = container`,
//! `specs/spec-container-engine.md`, section 7.2): one per workspace, seeing its worktree, what it
//! needs to run (read-only), and nothing else of the environment. It has no route to the outside:
//! its [`gateway`] lets the allowed domain names through. Engine-neutral: no adapter is named here.
//!
//! The declared tests of a workspace run the same way on a workstation without a runner
//! ([`Purpose::Tests`]), beside its agent and without anything in common with it.

use std::collections::BTreeMap;
use std::path::Path;

use crate::gateway::{self, Gateway};
use crate::{
    ContainerEngine, ContainerId, ContainerInfo, ContainerName, ContainerSpec, EngineError,
    ImageRef, Labels, Mount, NetworkAttachment, NetworkInfo, NetworkName, NetworkSpec, ObjectKind,
    PullPolicy, RemoveOpts, ResourceLimits, Selector, WorkspaceNames, LABEL_KIND, LABEL_PROJECT,
    LABEL_RUN, LABEL_WORKSPACE,
};

/// Where the worktree is in the container.
pub const WORKTREE_DIR: &str = "/workspace";
/// The home folder of the agent: in memory, gone with the container.
pub const HOME_DIR: &str = "/home/agent";
const TMPFS_BYTES: u64 = 256 << 20;

/// What the container of a workspace is for. The objects of one are never those of the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Agent,
    /// A run of the declared tests, on a checkout of its own. Not labelled for the workspace: the
    /// audit of its application would refuse a checkout that is not its worktree, so
    /// `workspace.down` removes these objects by itself.
    Tests,
}

impl Purpose {
    fn kind(self) -> ObjectKind {
        match self {
            Self::Agent => ObjectKind::Agent,
            Self::Tests => ObjectKind::Run,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Agent => LABEL_WORKSPACE,
            Self::Tests => LABEL_RUN,
        }
    }

    /// `agent-<slug>` or `tests-<slug>`. Not a `ws-` name: the objects of an agent belong to the
    /// workspace by their label, so that `workspace.down` removes them and the posture audit
    /// covers the container like any other.
    pub fn name(self, workspace: &WorkspaceNames) -> String {
        let prefix = match self {
            Self::Agent => "agent",
            Self::Tests => "tests",
        };
        format!("{prefix}-{}", workspace.slug())
    }

    /// `_` is in no slug: the gateway of `demo` never has the name of the agent of another
    /// workspace.
    pub fn gateway_name(self, workspace: &WorkspaceNames) -> String {
        format!("{}_gateway", self.name(workspace))
    }

    fn selector(self, workspace: &WorkspaceNames) -> Result<Selector, EngineError> {
        Selector::label(self.label(), workspace.slug())
    }

    fn owns(self, labels: &BTreeMap<String, String>) -> bool {
        labels.get(LABEL_KIND).map(String::as_str) == Some(self.kind().as_str())
    }
}

/// Something the agent reads: its program, its brief. Never writable, so that no session changes
/// what the next one runs.
#[derive(Debug, Clone, Copy)]
pub struct Input<'a> {
    /// A file or a folder of the environment, absolute.
    pub source: &'a Path,
    /// Its place in the container, outside the worktree.
    pub target: &'a str,
}

/// What the caller decides about one agent.
#[derive(Debug, Clone)]
pub struct Agent<'a> {
    pub purpose: Purpose,
    pub workspace: &'a WorkspaceNames,
    pub environment: &'a str,
    pub project: &'a str,
    /// The workspace's Git worktree, absolute, as Git created it.
    pub worktree: &'a Path,
    /// From the project (`agents.image` or the role's own), pinned by digest.
    pub image: ImageRef,
    /// The program and its arguments: the entry point of the image is not used.
    pub argv: Vec<String>,
    /// The whole environment of the agent, besides `HOME` and the proxy variables. Nothing is
    /// inherited.
    pub env: BTreeMap<String, String>,
    pub inputs: &'a [Input<'a>],
    /// A folder of the environment for its home folder, when memory is too small for what it
    /// keeps there (the cache of a package manager). `None`: in memory.
    pub home: Option<&'a Path>,
    pub resources: ResourceLimits,
    pub gateway: Gateway<'a>,
}

/// The networks and the containers of one agent.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentPlan {
    /// The agent's, without a route to the outside, then the one the gateway goes out by.
    pub networks: [NetworkSpec; 2],
    pub gateway: ContainerSpec,
    pub container: ContainerSpec,
}

fn invalid(message: &str) -> EngineError {
    EngineError::InvalidSpec(message.to_string())
}

fn labels(agent: &Agent<'_>) -> Result<Labels, EngineError> {
    Labels::new(agent.purpose.kind(), agent.environment)?
        .with(LABEL_PROJECT, agent.project)?
        .with(agent.purpose.label(), agent.workspace.slug())
}

/// The worktree in [`WORKTREE_DIR`]. Refuses one that would give the container more than the
/// worktree: a link, or a `.git` that is not the plain file of a linked worktree (a clone would
/// expose every branch and the hooks that run on the environment).
pub fn worktree_mounts(worktree: &Path, read_only: bool) -> Result<Vec<Mount>, EngineError> {
    let is = |path: &Path, wanted: fn(&std::fs::Metadata) -> bool| {
        path.symlink_metadata().is_ok_and(|m| wanted(&m))
    };
    let git_file = worktree.join(".git");
    if !is(worktree, std::fs::Metadata::is_dir) || !is(&git_file, std::fs::Metadata::is_file) {
        return Err(invalid(
            "worktree: expected the folder of a linked Git worktree",
        ));
    }
    Ok(vec![
        Mount::Bind {
            source: gateway::utf8("worktree", worktree)?.into(),
            target: WORKTREE_DIR.into(),
            read_only,
        },
        // Git on the environment follows this file: nothing in a container may redirect it. The
        // folder it names is not in the container.
        Mount::Bind {
            source: gateway::utf8("worktree", &git_file)?.into(),
            target: format!("{WORKTREE_DIR}/.git"),
            read_only: true,
        },
    ])
}

/// Refuses an image that a tag could change, and what [`worktree_mounts`] refuses.
pub fn plan(agent: Agent<'_>) -> Result<AgentPlan, EngineError> {
    gateway::pinned("agent", &agent.image)?;
    let mounts = worktree_mounts(agent.worktree, false)?;
    let labels = labels(&agent)?;
    let inside = NetworkName::new(agent.purpose.name(agent.workspace))?;
    let outside = NetworkName::new(agent.purpose.gateway_name(agent.workspace))?;
    let network = |name: &NetworkName, internal| NetworkSpec {
        name: name.clone(),
        labels: labels.clone(),
        internal,
    };
    let networks = [network(&inside, true), network(&outside, false)];
    let gateway = gateway::container(
        agent.gateway,
        ContainerName::new(agent.purpose.gateway_name(agent.workspace))?,
        labels.clone(),
        &inside,
        &outside,
    )?;

    let mut container = ContainerSpec::new(
        ContainerName::new(agent.purpose.name(agent.workspace))?,
        agent.image,
        labels,
        agent.resources,
    );
    container.argv = agent.argv;
    container.skip_entrypoint = true;
    container.env = agent.env;
    container.env.insert("HOME".into(), HOME_DIR.into());
    for (key, value) in gateway::variables(gateway::ALIAS) {
        container.env.insert(key.into(), value);
    }
    container.workdir = Some(WORKTREE_DIR.into());
    container.mounts = mounts;
    for input in agent.inputs {
        // Mounting there would create the target in the worktree itself.
        if Path::new(input.target).starts_with(WORKTREE_DIR) {
            return Err(invalid("input: its place cannot be in the worktree"));
        }
        container.mounts.push(Mount::Bind {
            source: gateway::utf8("input", input.source)?.into(),
            target: input.target.into(),
            read_only: true,
        });
    }
    let tmpfs = |target: &str| Mount::Tmpfs {
        target: target.into(),
        size_bytes: TMPFS_BYTES,
    };
    container.mounts.push(tmpfs("/tmp"));
    container.mounts.push(match agent.home {
        None => tmpfs(HOME_DIR),
        Some(home) => Mount::Bind {
            source: gateway::utf8("home", home)?.into(),
            target: HOME_DIR.into(),
            read_only: false,
        },
    });
    container.networks = vec![NetworkAttachment {
        network: inside,
        aliases: Vec::new(),
    }];
    // Root of a rootless engine is the agent account, which owns the worktree; no capability.
    container.security.user = Some("0:0".into());
    container.validate()?;
    Ok(AgentPlan {
        networks,
        gateway,
        container,
    })
}

/// Create the networks, the gateway and the container of the agent, and start it. The images must
/// already be on the environment: no registry is contacted. What an earlier agent of the workspace
/// left is removed first, so that a network that already exists is not taken as it is. After an
/// error, nothing runs.
pub async fn start(
    engine: &dyn ContainerEngine,
    purpose: Purpose,
    workspace: &WorkspaceNames,
    plan: &AgentPlan,
) -> Result<ContainerId, EngineError> {
    for image in [&plan.gateway.image, &plan.container.image] {
        engine.ensure_image(image, PullPolicy::Never).await?;
    }
    remove(engine, purpose, workspace).await?;
    let started = async {
        for network in &plan.networks {
            engine.ensure_network(network).await?;
        }
        gateway::start(engine, &plan.gateway).await?;
        let id = engine.create(&plan.container).await?;
        engine.start(&id).await?;
        Ok(id)
    }
    .await;
    if started.is_err() {
        // The first error is the one to report; `workspace.down` removes what stays.
        let _ = remove(engine, purpose, workspace).await;
    }
    started
}

/// The container of the workspace's agent, in any state.
pub async fn find(
    engine: &dyn ContainerEngine,
    purpose: Purpose,
    workspace: &WorkspaceNames,
) -> Result<Option<ContainerInfo>, EngineError> {
    named(engine, purpose, workspace, purpose.name(workspace)).await
}

/// The container of its gateway, in any state.
pub async fn find_gateway(
    engine: &dyn ContainerEngine,
    purpose: Purpose,
    workspace: &WorkspaceNames,
) -> Result<Option<ContainerInfo>, EngineError> {
    named(engine, purpose, workspace, purpose.gateway_name(workspace)).await
}

async fn named(
    engine: &dyn ContainerEngine,
    purpose: Purpose,
    workspace: &WorkspaceNames,
    name: String,
) -> Result<Option<ContainerInfo>, EngineError> {
    let found = engine
        .list_containers(&purpose.selector(workspace)?)
        .await?;
    Ok(found
        .into_iter()
        .find(|c| c.name.as_str() == name && purpose.owns(&c.labels)))
}

/// Remove the agent of the workspace, running or not, with its gateway and its networks. Nothing
/// there is a success.
pub async fn remove(
    engine: &dyn ContainerEngine,
    purpose: Purpose,
    workspace: &WorkspaceNames,
) -> Result<(), EngineError> {
    let selector = purpose.selector(workspace)?;
    let opts = RemoveOpts {
        force: true,
        anonymous_volumes: true,
    };
    for container in engine.list_containers(&selector).await? {
        if purpose.owns(&container.labels) {
            engine.remove(&container.id, opts).await?;
        }
    }
    let networks: Vec<NetworkInfo> = engine.list_networks(&selector).await?;
    for network in networks.iter().filter(|n| purpose.owns(&n.labels)) {
        engine.remove_network(&network.name).await?;
    }
    Ok(())
}
