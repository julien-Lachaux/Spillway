//! The containerised agent, against `FakeEngine`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

use spillway_engine::agent::{self, Agent, AgentPlan, Input, Purpose};
use spillway_engine::gateway::{self, Gateway};
use spillway_engine::posture::MountRules;
use spillway_engine::testing::{FakeEngine, Op};
use spillway_engine::workspace::{self, Scope};
use spillway_engine::{
    ContainerEngine, ContainerName, ContainerSpec, EngineError, ImageRef, Labels, Mount,
    NetworkName, ObjectKind, ResourceLimits, Selector, WorkspaceNames, LABEL_KIND, LABEL_WORKSPACE,
};

fn pinned(name: &str) -> ImageRef {
    ImageRef::new(format!("localhost/{name}@sha256:{}", "a".repeat(64))).unwrap()
}

fn image() -> ImageRef {
    pinned("agents")
}

fn names() -> WorkspaceNames {
    WorkspaceNames::new("demo").unwrap()
}

/// With the images of the agent and of the gateway.
fn engine() -> FakeEngine {
    let engine = FakeEngine::new(NetworkName::new("edge").unwrap());
    engine.add_image(&image());
    engine.add_image(&pinned("gateway"));
    engine.say("agent-demo_gateway", gateway::READY);
    engine
}

async fn objects(engine: &FakeEngine) -> Vec<String> {
    let sel = Selector::label(LABEL_WORKSPACE, "demo").unwrap();
    let containers = engine.list_containers(&sel).await.unwrap();
    let networks = engine.list_networks(&sel).await.unwrap();
    containers
        .iter()
        .map(|c| c.name.to_string())
        .chain(networks.iter().map(|n| n.name.to_string()))
        .collect()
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
    plan_with(worktree, image(), &[])
}

fn plan_with(
    worktree: &Path,
    image: ImageRef,
    inputs: &[Input<'_>],
) -> Result<AgentPlan, EngineError> {
    agent::plan(Agent {
        purpose: Purpose::Agent,
        workspace: &names(),
        environment: "dev",
        project: "group/demo",
        worktree,
        image,
        argv: vec!["agent".into()],
        env: BTreeMap::from([("A".to_string(), "b".to_string())]),
        inputs,
        home: None,
        resources: limits(),
        gateway: Gateway {
            image: pinned("gateway"),
            program: Path::new("/usr/local/bin/spillway-env"),
            rules: Path::new("/etc/spillway/egress.toml"),
        },
    })
}

#[test]
fn the_container_sees_its_worktree_and_nothing_else() {
    let dir = worktree();
    let program = Input {
        source: Path::new("/usr/lib/agent"),
        target: "/opt/agent",
    };
    let found = plan_with(dir.path(), image(), &[program]).unwrap();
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
            (git.as_path(), "/workspace/.git", true),
            (Path::new("/usr/lib/agent"), "/opt/agent", true),
        ]
    );
    assert_eq!(spec.name.as_str(), "agent-demo");
    assert_eq!(spec.labels.as_map()[LABEL_KIND], "agent");
    assert_eq!(spec.labels.as_map()[LABEL_WORKSPACE], "demo");
    assert_eq!(spec.networks.len(), 1);
    assert_eq!(spec.networks[0].network.as_str(), "agent-demo");
    assert!(spec.security.read_only_rootfs && spec.security.cap_add.is_empty());
    assert!(spec.skip_entrypoint);
    assert_eq!(spec.env["A"], "b");
    assert_eq!(spec.env["HTTPS_PROXY"], "http://gateway:3128");
}

#[test]
fn only_the_gateway_has_a_way_out() {
    let dir = worktree();
    let found = plan(dir.path()).unwrap();
    let networks = found.networks.each_ref();
    assert_eq!(
        networks.map(|n| (n.name.as_str(), n.internal)),
        [("agent-demo", true), ("agent-demo_gateway", false)]
    );
    let gateway = &found.gateway;
    assert_eq!(gateway.name.as_str(), "agent-demo_gateway");
    let joined: Vec<_> = gateway
        .networks
        .iter()
        .map(|n| n.network.as_str())
        .collect();
    assert_eq!(joined, ["agent-demo", "agent-demo_gateway"]);
    assert_eq!(gateway.networks[0].aliases[0].as_str(), "gateway");
    // It sees none of the project, and changes nothing of the environment.
    assert_eq!(gateway.mounts.len(), 2);
    for mount in &gateway.mounts {
        let Mount::Bind {
            source, read_only, ..
        } = mount
        else {
            panic!("{mount:?}");
        };
        assert!(*read_only && !Path::new(source).starts_with(dir.path()));
    }
    assert_eq!(gateway.labels.as_map()[LABEL_KIND], "agent");
}

#[test]
fn an_image_that_a_tag_can_change_is_refused() {
    let dir = worktree();
    let tagged = ImageRef::new("docker.io/library/node:22").unwrap();
    let error = plan_with(dir.path(), tagged, &[]).unwrap_err();
    assert!(error.to_string().contains("pinned by digest"), "{error}");
}

#[test]
fn an_input_never_lands_in_the_worktree() {
    let dir = worktree();
    for target in ["/workspace", "/workspace/tool", "/workspace/.git", "/"] {
        let input = Input {
            source: Path::new("/usr/lib/agent"),
            target,
        };
        assert!(
            plan_with(dir.path(), image(), &[input]).is_err(),
            "{target}"
        );
    }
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
    let engine = engine();
    let dir = worktree();
    let plan = plan(dir.path()).unwrap();
    let first = agent::start(&engine, Purpose::Agent, &names(), &plan)
        .await
        .unwrap();
    // Again: what the first left is replaced.
    let id = agent::start(&engine, Purpose::Agent, &names(), &plan)
        .await
        .unwrap();
    assert_ne!(first, id);
    let found = agent::find(&engine, Purpose::Agent, &names())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.id, id);

    let edge = NetworkName::new("edge").unwrap();
    let scope = Scope::new(names(), &[], edge).unwrap();
    let mut mounts = MountRules::default();
    mounts.allow(dir.path());
    let report = workspace::audit(&engine, &scope, &limits(), Duration::from_secs(1), &mounts)
        .await
        .unwrap();
    assert!(!report.violated(), "{report:?}");

    let report = workspace::cleanup(&engine, &scope).await.unwrap();
    assert!(report.is_complete());
    let removed: Vec<_> = report.removed.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        removed,
        [
            "agent-demo",
            "agent-demo_gateway",
            "agent-demo",
            "agent-demo_gateway"
        ]
    );
}

#[tokio::test]
async fn removing_the_agent_leaves_the_application() {
    let engine = engine();
    let labels = Labels::new(ObjectKind::Workspace, "dev")
        .unwrap()
        .with(LABEL_WORKSPACE, "demo")
        .unwrap();
    let name = ContainerName::new("ws-demo-web").unwrap();
    let web = ContainerSpec::new(name, image(), labels, limits());
    engine.create(&web).await.unwrap();
    let dir = worktree();
    let plan = plan(dir.path()).unwrap();
    agent::start(&engine, Purpose::Agent, &names(), &plan)
        .await
        .unwrap();
    agent::remove(&engine, Purpose::Agent, &names())
        .await
        .unwrap();
    assert_eq!(objects(&engine).await, ["ws-demo-web"]);
    assert_eq!(
        agent::find(&engine, Purpose::Agent, &names()).await,
        Ok(None)
    );
    agent::remove(&engine, Purpose::Agent, &names())
        .await
        .unwrap();
}

#[tokio::test]
async fn a_missing_image_creates_nothing() {
    let engine = FakeEngine::new(NetworkName::new("edge").unwrap());
    engine.add_image(&pinned("gateway"));
    engine.add_remote_image(&image());
    let dir = worktree();
    let result = agent::start(
        &engine,
        Purpose::Agent,
        &names(),
        &plan(dir.path()).unwrap(),
    )
    .await;
    assert!(
        matches!(result, Err(EngineError::NotFound(_))),
        "{result:?}"
    );
    assert!(engine.calls().iter().all(|c| c.op == Op::EnsureImage));
}

#[tokio::test]
async fn after_an_agent_that_does_not_start_nothing_is_left() {
    for (op, name) in [
        (Op::Start, "agent-demo"),
        (Op::Start, "agent-demo_gateway"),
        (Op::Create, "agent-demo"),
    ] {
        let engine = engine();
        engine.fail_next(op, Some(name), EngineError::Timeout("slow".into()));
        let dir = worktree();
        let result = agent::start(
            &engine,
            Purpose::Agent,
            &names(),
            &plan(dir.path()).unwrap(),
        )
        .await;
        assert!(matches!(result, Err(EngineError::Timeout(_))), "{result:?}");
        assert_eq!(
            objects(&engine).await,
            Vec::<String>::new(),
            "{op:?} {name}"
        );
    }
}

#[tokio::test]
async fn an_agent_does_not_start_before_its_gateway_listens() {
    let engine = FakeEngine::new(NetworkName::new("edge").unwrap());
    engine.add_image(&image());
    engine.add_image(&pinned("gateway"));
    engine.say("agent-demo_gateway", "gateway: starting");
    let dir = worktree();
    let result = agent::start(
        &engine,
        Purpose::Agent,
        &names(),
        &plan(dir.path()).unwrap(),
    )
    .await;
    assert!(matches!(result, Err(EngineError::Timeout(_))), "{result:?}");
    assert_eq!(objects(&engine).await, Vec::<String>::new());
    let created = engine.calls().into_iter().filter(|c| c.op == Op::Create);
    assert_eq!(created.count(), 1, "the gateway only");
}
