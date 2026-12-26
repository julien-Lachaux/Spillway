//! The containerised agent, against `FakeEngine`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

use spillway_engine::agent::{self, Agent, AgentPlan};
use spillway_engine::posture::MountRules;
use spillway_engine::testing::{FakeEngine, Op};
use spillway_engine::workspace::{self, Scope};
use spillway_engine::{
    ContainerEngine, ContainerName, EngineError, ImageRef, Mount, NetworkName, ResourceLimits,
    Selector, WorkspaceNames, LABEL_KIND, LABEL_WORKSPACE,
};

fn image() -> ImageRef {
    ImageRef::new("localhost/agents").unwrap()
}

fn limits() -> ResourceLimits {
    ResourceLimits::new(1.0, 512 << 20, 256).unwrap()
}

/// What `git worktree add` leaves: a folder with a `.git` file.
fn worktree() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(".git"), "gitdir: /elsewhere\n").unwrap();
    dir
}

fn plan(worktree: &Path) -> Result<AgentPlan, EngineError> {
    agent::plan(Agent {
        workspace: &WorkspaceNames::new("demo").unwrap(),
        environment: "dev",
        project: "group/demo",
        worktree,
        image: image(),
        argv: vec!["agent".into()],
        env: BTreeMap::from([("A".to_string(), "b".to_string())]),
        resources: limits(),
    })
}

#[test]
fn the_container_sees_its_worktree_and_nothing_else() {
    let dir = worktree();
    let found = plan(dir.path()).unwrap();
    let spec = &found.container;
    let binds: Vec<_> = spec
        .mounts
        .iter()
        .filter_map(|m| match m {
            Mount::Bind {
                source,
                target,
                read_only,
            } => Some((Path::new(source), target.as_str(), *read_only)),
            Mount::Volume { .. } => panic!("no volume"),
            Mount::Tmpfs { .. } => None,
        })
        .collect();
    let git = dir.path().join(".git");
    assert_eq!(
        binds,
        [
            (dir.path(), "/workspace", false),
            (git.as_path(), "/workspace/.git", true)
        ]
    );
    assert_eq!(spec.name.as_str(), "agent-demo");
    assert_eq!(spec.labels.as_map()[LABEL_KIND], "agent");
    assert_eq!(spec.labels.as_map()[LABEL_WORKSPACE], "demo");
    assert_eq!(spec.networks.len(), 1);
    assert_eq!(spec.networks[0].network.as_str(), "agent-demo");
    assert!(spec.security.read_only_rootfs && spec.security.cap_add.is_empty());
    assert_eq!(spec.env.keys().collect::<Vec<_>>(), ["A", "HOME"]);
}

#[test]
fn a_folder_that_is_not_a_linked_worktree_is_refused() {
    let empty = tempfile::tempdir().unwrap();
    assert!(plan(empty.path()).is_err());

    // A clone: every branch, the hooks and the configuration.
    let clone = tempfile::tempdir().unwrap();
    fs::create_dir(clone.path().join(".git")).unwrap();
    assert!(plan(clone.path()).is_err());

    let dir = worktree();
    let parent = tempfile::tempdir().unwrap();
    let link = parent.path().join("link");
    std::os::unix::fs::symlink(dir.path(), &link).unwrap();
    assert!(plan(&link).is_err());

    let linked_git = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(dir.path().join(".git"), linked_git.path().join(".git")).unwrap();
    assert!(plan(linked_git.path()).is_err());
}

#[tokio::test]
async fn it_starts_passes_the_audit_and_goes_with_the_workspace() {
    let edge = NetworkName::new("edge").unwrap();
    let engine = FakeEngine::new(edge.clone());
    engine.add_image(&image());
    let dir = worktree();
    agent::start(&engine, &plan(dir.path()).unwrap())
        .await
        .unwrap();

    let names = WorkspaceNames::new("demo").unwrap();
    let scope = Scope::new(names, &[], edge).unwrap();
    let mut mounts = MountRules::default();
    mounts.allow(dir.path());
    let report = workspace::audit(&engine, &scope, &limits(), Duration::from_secs(1), &mounts)
        .await
        .unwrap();
    assert!(!report.violated(), "{report:?}");

    let report = workspace::cleanup(&engine, &scope).await.unwrap();
    assert!(report.is_complete());
    let removed: Vec<_> = report.removed.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(removed, ["agent-demo", "agent-demo"]);
}

#[tokio::test]
async fn a_missing_image_creates_nothing() {
    let engine = FakeEngine::new(NetworkName::new("edge").unwrap());
    engine.add_remote_image(&image());
    let dir = worktree();
    let result = agent::start(&engine, &plan(dir.path()).unwrap()).await;
    assert!(
        matches!(result, Err(EngineError::NotFound(_))),
        "{result:?}"
    );
    assert!(engine.calls().iter().all(|c| c.op == Op::EnsureImage));
}

#[tokio::test]
async fn a_container_that_does_not_start_is_removed() {
    let engine = FakeEngine::new(NetworkName::new("edge").unwrap());
    engine.add_image(&image());
    engine.fail_next(Op::Start, None, EngineError::Timeout("slow".into()));
    let dir = worktree();
    let result = agent::start(&engine, &plan(dir.path()).unwrap()).await;
    assert!(matches!(result, Err(EngineError::Timeout(_))), "{result:?}");
    let name = ContainerName::new("agent-demo").unwrap();
    let all = engine
        .list_containers(&Selector::label(LABEL_WORKSPACE, "demo").unwrap())
        .await
        .unwrap();
    assert!(all.iter().all(|c| c.name != name), "{all:?}");
}
