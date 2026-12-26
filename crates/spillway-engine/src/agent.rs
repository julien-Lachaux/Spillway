//! The container of a containerised agent (`agents.isolation = container`,
//! `specs/spec-container-engine.md`, section 7.2): one per workspace, seeing its worktree and
//! nothing else of the environment. Engine-neutral: no adapter is named here.

use std::collections::BTreeMap;
use std::path::Path;

use crate::{
    ContainerEngine, ContainerId, ContainerName, ContainerSpec, EngineError, ImageRef, Labels,
    Mount, NetworkAttachment, NetworkName, NetworkSpec, ObjectKind, PullPolicy, RemoveOpts,
    ResourceLimits, WorkspaceNames, LABEL_PROJECT, LABEL_WORKSPACE,
};

/// Where the worktree is in the container.
pub const WORKTREE_DIR: &str = "/workspace";
/// The home folder of the agent: in memory, gone with the container.
pub const HOME_DIR: &str = "/home/agent";
const TMPFS_BYTES: u64 = 256 << 20;

/// What the caller decides about one agent.
#[derive(Debug, Clone)]
pub struct Agent<'a> {
    pub workspace: &'a WorkspaceNames,
    pub environment: &'a str,
    pub project: &'a str,
    /// The workspace's Git worktree, absolute, as Git created it.
    pub worktree: &'a Path,
    /// From the project (`agents.image` or the role's own).
    pub image: ImageRef,
    pub argv: Vec<String>,
    /// The whole environment of the agent, besides `HOME`. Nothing is inherited.
    pub env: BTreeMap<String, String>,
    pub resources: ResourceLimits,
}

/// The network and the container of one agent.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentPlan {
    pub network: NetworkSpec,
    pub container: ContainerSpec,
}

fn invalid(message: &str) -> EngineError {
    EngineError::InvalidSpec(message.to_string())
}

/// `agent-<slug>`. Not a `ws-` name: the objects belong to the workspace by their label, so that
/// `workspace.down` removes them and the posture audit covers the container like any other.
pub fn name(workspace: &WorkspaceNames) -> String {
    format!("agent-{}", workspace.slug())
}

/// Refuses a worktree that would give the container more than the worktree: a link, or a `.git`
/// that is not the plain file of a linked worktree (a clone would expose every branch and the
/// hooks that run on the environment).
pub fn plan(agent: Agent<'_>) -> Result<AgentPlan, EngineError> {
    let is = |path: &Path, wanted: fn(&std::fs::Metadata) -> bool| {
        path.symlink_metadata().is_ok_and(|m| wanted(&m))
    };
    let git_file = agent.worktree.join(".git");
    if !is(agent.worktree, std::fs::Metadata::is_dir) || !is(&git_file, std::fs::Metadata::is_file)
    {
        return Err(invalid(
            "worktree: expected the folder of a linked Git worktree",
        ));
    }
    let (Some(worktree), Some(git_file)) = (agent.worktree.to_str(), git_file.to_str()) else {
        return Err(invalid("worktree: expected a UTF-8 path"));
    };
    let labels = Labels::new(ObjectKind::Agent, agent.environment)?
        .with(LABEL_PROJECT, agent.project)?
        .with(LABEL_WORKSPACE, agent.workspace.slug())?;
    let network = NetworkSpec {
        name: NetworkName::new(name(agent.workspace))?,
        labels: labels.clone(),
        // The agent reaches its model provider.
        internal: false,
    };
    let mut container = ContainerSpec::new(
        ContainerName::new(name(agent.workspace))?,
        agent.image,
        labels,
        agent.resources,
    );
    container.argv = agent.argv;
    container.env = agent.env;
    container.env.insert("HOME".into(), HOME_DIR.into());
    container.workdir = Some(WORKTREE_DIR.into());
    container.mounts = vec![
        Mount::Bind {
            source: worktree.into(),
            target: WORKTREE_DIR.into(),
            read_only: false,
        },
        // Git on the environment follows this file: the agent must not redirect it.
        Mount::Bind {
            source: git_file.into(),
            target: format!("{WORKTREE_DIR}/.git"),
            read_only: true,
        },
    ];
    for target in ["/tmp", HOME_DIR] {
        container.mounts.push(Mount::Tmpfs {
            target: target.into(),
            size_bytes: TMPFS_BYTES,
        });
    }
    container.networks = vec![NetworkAttachment {
        network: network.name.clone(),
        aliases: Vec::new(),
    }];
    // Root of a rootless engine is the agent account, which owns the worktree; no capability.
    container.security.user = Some("0:0".into());
    container.validate()?;
    Ok(AgentPlan { network, container })
}

/// Create the agent's network and container, and start it. The image must already be on the
/// environment: no registry is contacted. A container that does not start is removed.
pub async fn start(
    engine: &dyn ContainerEngine,
    plan: &AgentPlan,
) -> Result<ContainerId, EngineError> {
    engine
        .ensure_image(&plan.container.image, PullPolicy::Never)
        .await?;
    engine.ensure_network(&plan.network).await?;
    let id = engine.create(&plan.container).await?;
    if let Err(error) = engine.start(&id).await {
        let opts = RemoveOpts {
            force: true,
            anonymous_volumes: true,
        };
        // The first error is the one to report; `workspace.down` removes what stays.
        let _ = engine.remove(&id, opts).await;
        return Err(error);
    }
    Ok(id)
}
