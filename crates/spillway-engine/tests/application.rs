//! The application of an isolated workspace, against `FakeEngine`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

use spillway_engine::application::{self, Application, ApplicationPlan, Front, Service};
use spillway_engine::posture::MountRules;
use spillway_engine::testing::{FakeEngine, Op};
use spillway_engine::workspace::{self, Scope};
use spillway_engine::{
    gateway, AddedCapability, ContainerSpec, DnsLabel, EngineError, GroupSpec, ImageRef, Mount,
    NetworkName, ResourceLimits, WorkspaceNames,
};

fn pinned(name: &str) -> ImageRef {
    ImageRef::new(format!("localhost/{name}@sha256:{}", "a".repeat(64))).unwrap()
}

fn names() -> WorkspaceNames {
    WorkspaceNames::new("demo").unwrap()
}

fn edge() -> NetworkName {
    NetworkName::new("edge").unwrap()
}

fn scope() -> Scope {
    Scope::new(names(), &[], edge()).unwrap()
}

fn limits() -> ResourceLimits {
    ResourceLimits::new(1.0, 512 << 20, 256).unwrap()
}

fn engine() -> FakeEngine {
    let engine = FakeEngine::new(edge());
    engine.add_network("edge", &[]).unwrap();
    for name in ["node", "db", "gateway"] {
        engine.add_image(&pinned(name));
    }
    engine.say("ws-demo-web", gateway::READY);
    engine
}

fn worktree() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(".git"), "gitdir: /elsewhere\n").unwrap();
    dir
}

fn service(name: &str, image: &str) -> Service {
    Service {
        name: DnsLabel::new(name).unwrap(),
        image: pinned(image),
        argv: Vec::new(),
        env: BTreeMap::new(),
        worktree: None,
        volumes: BTreeMap::new(),
        tmpfs: Vec::new(),
        user: None,
        capabilities: Vec::new(),
    }
}

fn plan(
    worktree: &Path,
    change: impl FnOnce(&mut Service),
) -> Result<ApplicationPlan, EngineError> {
    let mut app = service("site", "node");
    app.worktree = Some(false);
    change(&mut app);
    let mut db = service("db", "db");
    db.volumes = BTreeMap::from([(DnsLabel::new("data").unwrap(), "/data".into())]);
    db.capabilities = vec![AddedCapability::Chown];
    application::plan(Application {
        workspace: &names(),
        environment: "dev",
        project: "group/demo",
        worktree,
        serving: (app, 3000),
        others: vec![db],
        resources: limits(),
        ceiling: (2.0, 1 << 30),
        front: Front {
            image: pinned("gateway"),
            program: Path::new("/usr/local/bin/spillway-env"),
            edge: &edge(),
        },
    })
}

fn networks(spec: &ContainerSpec) -> Vec<(&str, Vec<&str>)> {
    spec.networks
        .iter()
        .map(|n| {
            let aliases = n.aliases.iter().map(|a| a.as_str()).collect();
            (n.network.as_str(), aliases)
        })
        .collect()
}

#[test]
fn only_the_front_is_on_the_shared_network() {
    let dir = worktree();
    let found = plan(dir.path(), |_| ()).unwrap();
    assert!(found.network.internal);
    let [db, app] = &found.containers[..] else {
        panic!("{:?}", found.containers);
    };
    assert_eq!(app.name.as_str(), "ws-demo_app");
    assert_eq!(networks(app), [("ws-demo_inside", vec!["site"])]);
    assert_eq!(db.name.as_str(), "ws-demo_app_db");
    assert_eq!(networks(db), [("ws-demo_inside", vec!["db"])]);
    assert_eq!(found.front.name.as_str(), "ws-demo-web");
    assert_eq!(
        networks(&found.front),
        [("ws-demo_inside", vec![]), ("edge", vec!["ws-demo-web"])]
    );
    assert_eq!(
        found.front.argv,
        ["/spillway-env", "forward", "ws-demo_app:3000"]
    );
    assert!(found.front.security.cap_add.is_empty());
}

#[test]
fn a_container_is_given_the_worktree_and_volumes_of_the_workspace_only() {
    let dir = worktree();
    let found = plan(dir.path(), |app| app.worktree = Some(true)).unwrap();
    let [db, app] = &found.containers[..] else {
        panic!("{:?}", found.containers);
    };
    let git = dir.path().join(".git");
    let binds: Vec<_> = app
        .mounts
        .iter()
        .map(|m| match m {
            Mount::Bind {
                source,
                target,
                read_only,
            } => (Path::new(source), target.as_str(), *read_only),
            _ => panic!("{m:?}"),
        })
        .collect();
    assert_eq!(
        binds,
        [
            (dir.path(), "/workspace", true),
            (git.as_path(), "/workspace/.git", true)
        ]
    );
    assert_eq!(found.volumes.len(), 1);
    assert_eq!(found.volumes[0].name.as_str(), "ws-demo_data_data");
    assert!(
        matches!(&db.mounts[..], [Mount::Volume { name, .. }] if *name == found.volumes[0].name)
    );
    for spec in [db, app] {
        assert!(spec.security.read_only_rootfs);
        assert_eq!(spec.resources, limits());
    }
}

#[test]
fn what_would_give_more_is_refused() {
    let dir = worktree();
    let tagged = plan(dir.path(), |app| {
        app.image = ImageRef::new("docker.io/library/node:22").unwrap();
    });
    assert!(tagged.is_err());
    let volume = |target: &str| {
        plan(dir.path(), |app| {
            app.volumes = BTreeMap::from([(DnsLabel::new("v").unwrap(), target.into())]);
        })
    };
    assert!(volume("/workspace/node_modules").is_ok());
    // In place of the read-only file that Git on the environment follows, or of the system's.
    for target in ["/workspace/.git", "/workspace", "/proc", "/dev/x", "/"] {
        assert!(volume(target).is_err(), "{target}");
    }
    let clone = tempfile::tempdir().unwrap();
    fs::create_dir(clone.path().join(".git")).unwrap();
    assert!(plan(clone.path(), |_| ()).is_err());
}

#[tokio::test]
async fn it_is_replaced_keeps_its_volumes_passes_the_audit_and_is_cleaned_up() {
    let engine = engine();
    // Left by a free command, before the project was isolated.
    engine.add_network("ws-demo_inside", &[]).unwrap();
    let dir = worktree();
    let plan = plan(dir.path(), |_| ()).unwrap();
    application::start(&engine, &scope(), &plan).await.unwrap();
    application::start(&engine, &scope(), &plan).await.unwrap();
    let (containers, _, volumes) = engine.objects();
    assert_eq!(containers, ["ws-demo-web", "ws-demo_app", "ws-demo_app_db"]);
    assert_eq!(volumes, ["ws-demo_data_data"]);
    assert!(!engine.calls().iter().any(|c| c.op == Op::RemoveVolume));

    let mut mounts = MountRules::default();
    mounts.allow(dir.path());
    let grace = Duration::from_secs(1);
    let report = workspace::audit(&engine, &scope(), &limits(), grace, &mounts)
        .await
        .unwrap();
    assert!(!report.violated(), "{report:?}");
    assert!(workspace::cleanup(&engine, &scope())
        .await
        .unwrap()
        .is_complete());
    let (containers, _, volumes) = engine.objects();
    assert!(containers.is_empty() && volumes.is_empty());
}

#[tokio::test]
async fn a_missing_image_changes_nothing() {
    let engine = engine();
    let dir = worktree();
    let first = plan(dir.path(), |_| ()).unwrap();
    application::start(&engine, &scope(), &first).await.unwrap();
    let before = engine.objects();
    let other = plan(dir.path(), |app| app.image = pinned("absent")).unwrap();
    let result = application::start(&engine, &scope(), &other).await;
    assert!(
        matches!(result, Err(EngineError::NotFound(_))),
        "{result:?}"
    );
    assert_eq!(engine.objects(), before);
}

#[tokio::test]
async fn the_containers_of_the_project_share_a_ceiling() {
    let dir = worktree();
    let found = plan(dir.path(), |_| ()).unwrap();
    assert_eq!(found.group.name.as_str(), "ws-demo_limits");
    assert_eq!(
        (found.group.cpus(), found.group.memory_bytes()),
        (2.0, 1 << 30)
    );
    for spec in &found.containers {
        assert_eq!(
            spec.group.as_ref(),
            Some(&found.group.name),
            "{}",
            spec.name
        );
    }
    assert_eq!(found.front.group, None);

    let engine = engine();
    application::start(&engine, &scope(), &found).await.unwrap();
    // Again with another ceiling: the group is a new one.
    let mut other = found.clone();
    let labels = found.group.labels.clone();
    other.group = GroupSpec::new(found.group.name.clone(), labels, 1.0, 512 << 20).unwrap();
    application::start(&engine, &scope(), &other).await.unwrap();
    assert_eq!(engine.groups(), [other.group]);

    let error = application::remove_group(&engine, &names()).await;
    assert!(matches!(error, Err(EngineError::Conflict(_))), "{error:?}");
    application::remove(&engine, &scope(), &names())
        .await
        .unwrap();
    assert_eq!(engine.groups(), []);
    application::remove_group(&engine, &names()).await.unwrap();
}
