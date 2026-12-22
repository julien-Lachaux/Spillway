//! What `spillway-env` relies on, against `FakeEngine`: cleanup, audit, stats, logs.

use std::time::Duration;

use spillway_engine::posture::Violation;
use spillway_engine::testing::{FakeContainer, FakeEngine, Op};
use spillway_engine::workspace::{self, Scope};
use spillway_engine::{
    Capabilities, CapabilityName, ContainerEngine, ContainerId, ContainerInfo, ContainerName,
    ContainerPosture, ContainerSpec, ContainerState, DeclaredLimits, EngineError, ImageRef, Labels,
    LogQuery, NetworkName, ObjectKind, ObservedLimits, ResourceLimits, Timestamp, WorkspaceNames,
    LABEL_KIND, LABEL_WORKSPACE,
};

const GRACE: Duration = Duration::from_secs(1);

fn fake() -> FakeEngine {
    FakeEngine::new(NetworkName::new("edge").unwrap())
}

fn scope(slug: &str, others: &[&str]) -> Scope {
    let others: Vec<_> = others
        .iter()
        .map(|s| WorkspaceNames::new(*s).unwrap())
        .collect();
    let edge = NetworkName::new("edge").unwrap();
    Scope::new(WorkspaceNames::new(slug).unwrap(), &others, edge).unwrap()
}

fn safe() -> ContainerPosture {
    ContainerPosture {
        no_new_privileges: true,
        read_only_rootfs: true,
        limits: ObservedLimits {
            cpus: Some(1.0),
            memory_bytes: Some(1000),
            pids: Some(64),
        },
        ..Default::default()
    }
}

fn applicable() -> ResourceLimits {
    ResourceLimits::new(1.0, 512 << 20, 256).unwrap()
}

fn add(engine: &FakeEngine, name: &str) -> ContainerId {
    engine
        .add_container(FakeContainer::running(name, safe()))
        .unwrap()
}

fn runtime(message: &str) -> EngineError {
    EngineError::Runtime {
        message: message.into(),
    }
}

#[tokio::test]
async fn cleanup_removes_containers_then_volumes_then_networks() {
    let engine = fake();
    let mut web = FakeContainer::running("ws-demo-web", safe());
    web.networks = vec!["edge".into(), "ws-demo_app".into()];
    web.volumes = vec!["ws-demo_data".into()];
    engine.add_container(web).unwrap();
    engine.add_volume("ws-demo_data", &[]).unwrap();
    engine
        .add_volume("shared-cache", &[(LABEL_WORKSPACE, "demo")])
        .unwrap();
    engine.add_network("ws-demo_app", &[]).unwrap();
    engine.add_network("edge", &[]).unwrap();

    let report = workspace::cleanup(&engine, &scope("demo", &[]))
        .await
        .unwrap();
    assert!(report.is_complete());
    let names: Vec<_> = report.removed.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        names,
        ["ws-demo-web", "shared-cache", "ws-demo_data", "ws-demo_app"]
    );
    assert_eq!(engine.objects(), (vec![], vec!["edge".into()], vec![]));
}

#[tokio::test]
async fn cleanup_keeps_what_belongs_to_others() {
    let engine = fake();
    for name in ["ws-demo-2-web", "ws-demo2-web", "other", "traefik"] {
        add(&engine, name);
    }
    engine.add_volume("ws-demo-2_data", &[]).unwrap();
    engine
        .add_volume("ws-demo-cache", &[(LABEL_WORKSPACE, "elsewhere")])
        .unwrap();
    engine
        .add_volume("ws-demo-infra", &[(LABEL_KIND, "infra")])
        .unwrap();
    // A project labelling the edge network as its own changes nothing.
    engine
        .add_network("edge", &[(LABEL_WORKSPACE, "demo")])
        .unwrap();
    let before = engine.objects();
    let report = workspace::cleanup(&engine, &scope("demo", &["demo-2"]))
        .await
        .unwrap();
    assert_eq!(report, workspace::CleanupReport::default());
    assert_eq!(engine.objects(), before);
}

#[tokio::test]
async fn cleanup_survives_failures_and_finishes_on_the_next_run() {
    let engine = fake();
    for name in ["ws-demo-a", "ws-demo-b"] {
        add(&engine, name);
    }
    engine.add_volume("ws-demo_data", &[]).unwrap();
    engine.add_network("ws-demo_app", &[]).unwrap();
    engine.fail_next(Op::Remove, Some("ws-demo-a"), runtime("busy"));
    engine.fail_next(Op::ListVolumes, None, runtime("locked"));

    let scope = scope("demo", &[]);
    let report = workspace::cleanup(&engine, &scope).await.unwrap();
    assert_eq!(report.failures.len(), 2);
    assert_eq!(report.failures[0].name.as_deref(), Some("ws-demo-a"));
    assert_eq!(report.failures[1].name, None);
    assert_eq!(engine.objects().0, ["ws-demo-a"]);
    assert!(engine.objects().1.is_empty());

    let report = workspace::cleanup(&engine, &scope).await.unwrap();
    assert!(report.is_complete());
    assert_eq!(engine.objects(), (vec![], vec![], vec![]));
}

#[tokio::test]
async fn cleanup_removes_dependent_containers_whatever_the_order() {
    let engine = fake();
    let base = add(&engine, "ws-demo-a");
    let mut posture = safe();
    posture.joined_container = Some(base.to_string());
    engine
        .add_container(FakeContainer::running("ws-demo-b", posture))
        .unwrap();
    let report = workspace::cleanup(&engine, &scope("demo", &[]))
        .await
        .unwrap();
    assert!(report.is_complete(), "{report:?}");
    assert_eq!(report.removed.len(), 2);
}

#[tokio::test]
async fn a_lying_engine_cannot_widen_the_cleanup() {
    let engine = fake();
    let id = add(&engine, "precious");
    engine.list_rogue_container(ContainerInfo {
        id,
        name: ContainerName::new("precious").unwrap(),
        labels: Default::default(),
        state: ContainerState::Running,
        networks: vec![],
        created_at: None,
    });
    let report = workspace::cleanup(&engine, &scope("demo", &[]))
        .await
        .unwrap();
    assert!(report.removed.is_empty());
    assert_eq!(engine.objects().0, ["precious"]);
}

#[tokio::test]
async fn malformed_output_removes_nothing_of_that_type() {
    let engine = fake();
    add(&engine, "ws-demo-web");
    let bad = EngineError::UntrustedOutput("bad".into());
    engine.fail_next(Op::ListContainers, None, bad.clone());
    let report = workspace::cleanup(&engine, &scope("demo", &[]))
        .await
        .unwrap();
    assert_eq!(report.failures[0].error, bad);
    assert_eq!(engine.objects().0, ["ws-demo-web"]);
}

#[tokio::test]
async fn one_violation_stops_the_whole_workspace_only() {
    let engine = fake();
    add(&engine, "ws-demo-web");
    add(&engine, "ws-other-web");
    let mut posture = safe();
    posture.privileged = true;
    posture.limits.cpus = None;
    engine
        .add_container(FakeContainer::running("ws-demo-db", posture))
        .unwrap();
    let report = workspace::audit(&engine, &scope("demo", &[]), &applicable(), GRACE)
        .await
        .unwrap();
    assert!(report.violated());
    assert_eq!(report.findings.len(), 1);
    assert_eq!(report.findings[0].container.as_str(), "ws-demo-db");
    assert_eq!(
        report.findings[0].violations,
        [Violation::Privileged, Violation::NoCpuLimit]
    );
    assert_eq!(
        report.error_message().unwrap(),
        "posture_violation: ws-demo-db: privileged container (criterion 3); \
         ws-demo-db: no CPU limit (criterion 4)"
    );
    let stopped: Vec<_> = report.stopped.iter().map(|n| n.as_str()).collect();
    assert_eq!(stopped, ["ws-demo-db", "ws-demo-web"]);
    let stops = engine.calls().into_iter().filter(|c| c.op == Op::Stop);
    assert!(stops.into_iter().all(|c| c.target != "ws-other-web"));
}

#[tokio::test]
async fn a_limit_above_the_applicable_one_warns_and_stops_nothing() {
    let engine = fake();
    add(&engine, "ws-demo-web");
    let mut posture = safe();
    posture.limits.cpus = Some(2.0);
    posture.limits.memory_bytes = Some(1 << 30);
    engine
        .add_container(FakeContainer::running("ws-demo-db", posture))
        .unwrap();
    let scope = scope("demo", &[]);
    let report = workspace::audit(&engine, &scope, &applicable(), GRACE)
        .await
        .unwrap();
    assert!(!report.violated() && report.stopped.is_empty());
    assert_eq!(report.error_message(), None);
    assert_eq!(
        report.warnings(),
        [
            "limit_exceeded: ws-demo-db: CPU limit 2 is above the applicable limit 1 (criterion 4)",
            "limit_exceeded: ws-demo-db: memory limit 1024m is above the applicable limit 512m \
             (criterion 4)",
        ]
    );
    // The project declares what its containers need: nothing to report.
    let declared = DeclaredLimits {
        cpus: Some(2.0),
        memory_bytes: Some(1 << 30),
        pids: None,
    };
    let limits = applicable().with_declared(&declared).unwrap();
    let report = workspace::audit(&engine, &scope, &limits, GRACE)
        .await
        .unwrap();
    assert!(report.findings.is_empty(), "{report:?}");
}

#[tokio::test]
async fn advisories_do_not_fail_the_workspace() {
    let engine = fake();
    let mut posture = safe();
    posture.read_only_rootfs = false;
    engine
        .add_container(FakeContainer::running("ws-demo-db", posture))
        .unwrap();
    let report = workspace::audit(&engine, &scope("demo", &[]), &applicable(), GRACE)
        .await
        .unwrap();
    assert!(!report.violated() && report.stopped.is_empty());
    assert_eq!(report.error_message(), None);
    assert_eq!(report.findings[0].advisories.len(), 1);
}

/// Privileged, so that the audit reports and stops whatever it covers.
fn labelled(engine: &FakeEngine, name: &str, labels: &[(&str, &str)]) {
    let mut posture = safe();
    posture.privileged = true;
    let mut container = FakeContainer::running(name, posture);
    container.labels = labels
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    engine.add_container(container).unwrap();
}

#[tokio::test]
async fn the_audit_covers_the_workspace_name_whatever_the_labels_but_cleanup_does_not() {
    let engine = fake();
    labelled(&engine, "ws-demo-infra", &[(LABEL_KIND, "infra")]);
    labelled(&engine, "ws-demo-moved", &[(LABEL_WORKSPACE, "demo-2")]);
    labelled(
        &engine,
        "custom-name",
        &[(LABEL_WORKSPACE, "demo"), (LABEL_KIND, "infra")],
    );
    labelled(&engine, "traefik", &[]);
    labelled(&engine, "ws-demo-2-web", &[(LABEL_KIND, "infra")]);

    let demo = scope("demo", &["demo-2"]);
    let report = workspace::audit(&engine, &demo, &applicable(), GRACE)
        .await
        .unwrap();
    let audited = ["custom-name", "ws-demo-infra", "ws-demo-moved"];
    let found: Vec<_> = report
        .findings
        .iter()
        .map(|f| f.container.as_str())
        .collect();
    assert_eq!(found, audited);
    let stopped: Vec<_> = report.stopped.iter().map(|n| n.as_str()).collect();
    assert_eq!(stopped, audited);

    let before = engine.objects();
    let report = workspace::cleanup(&engine, &demo).await.unwrap();
    assert_eq!(report, workspace::CleanupReport::default());
    assert_eq!(engine.objects(), before);
}

#[tokio::test]
async fn the_audit_fails_closed() {
    let engine = fake();
    add(&engine, "ws-demo-a");
    add(&engine, "ws-demo-b");
    let bad = EngineError::UntrustedOutput("bad".into());
    engine.fail_next(Op::Inspect, Some("ws-demo-a"), bad);
    engine.fail_next(Op::Stop, Some("ws-demo-b"), runtime("stuck"));
    let scope = scope("demo", &[]);
    let report = workspace::audit(&engine, &scope, &applicable(), GRACE)
        .await
        .unwrap();
    assert!(matches!(
        report.findings[0].violations[..],
        [Violation::NotInspectable(_)]
    ));
    assert_eq!(report.stopped.len(), 1);
    assert_eq!(report.stop_failures[0].0.as_str(), "ws-demo-b");
    // A container that vanished is not a violation.
    let gone = EngineError::NotFound("x".into());
    engine.fail_next(Op::Inspect, Some("ws-demo-a"), gone);
    let report = workspace::audit(&engine, &scope, &applicable(), GRACE)
        .await
        .unwrap();
    assert!(!report.violated());
}

#[tokio::test]
async fn stats_cover_running_containers_in_the_contract_shape() {
    let engine = fake();
    add(&engine, "ws-demo-web");
    let mut done = FakeContainer::running("ws-demo-migrate", safe());
    done.state = ContainerState::Exited;
    engine.add_container(done).unwrap();
    let stats = workspace::stats(&engine, &scope("demo", &[]))
        .await
        .unwrap();
    let json = serde_json::to_value(&stats).unwrap();
    assert_eq!(
        json,
        serde_json::json!([{
            "name": "ws-demo-web", "cpu_percent": 1.5,
            "mem_bytes": 500, "mem_limit_bytes": 1000, "pids": 1
        }])
    );
}

#[tokio::test]
async fn logs_are_merged_by_time_cleaned_and_capped() {
    let engine = fake();
    let at = |secs| Timestamp::from_unix(secs).unwrap();
    let mut web = FakeContainer::running("ws-demo-web", safe());
    web.log = vec![(at(1), "one".into()), (at(3), "thr\u{1b}[0mee".into())];
    let mut db = FakeContainer::running("ws-demo-db", safe());
    db.log = vec![(at(2), "two".into()), (at(4), "four".into())];
    engine.add_container(web).unwrap();
    engine.add_container(db).unwrap();
    let lines = workspace::logs(&engine, &scope("demo", &[]), &LogQuery::tail(3))
        .await
        .unwrap();
    let json = serde_json::to_value(&lines).unwrap();
    assert_eq!(
        json,
        serde_json::json!([
            {"container": "ws-demo-db", "time": "1970-01-01T00:00:02Z", "text": "two"},
            {"container": "ws-demo-web", "time": "1970-01-01T00:00:03Z", "text": "thr[0mee"},
            {"container": "ws-demo-db", "time": "1970-01-01T00:00:04Z", "text": "four"}
        ])
    );
}

#[tokio::test]
async fn a_missing_capability_creates_nothing() {
    type Remove = fn(&mut Capabilities);
    let cases: [(CapabilityName, Remove); 5] = [
        (CapabilityName::Rootless, |c| c.rootless = false),
        (CapabilityName::CpuLimit, |c| c.limits.cpu = false),
        (CapabilityName::MemoryLimit, |c| c.limits.memory = false),
        (CapabilityName::PidsLimit, |c| c.limits.pids = false),
        (CapabilityName::ReadOnlyRootfs, |c| {
            c.read_only_rootfs = false
        }),
    ];
    let image = ImageRef::new("localhost/app").unwrap();
    let spec = ContainerSpec::new(
        ContainerName::new("ws-demo-web").unwrap(),
        image.clone(),
        Labels::new(ObjectKind::Workspace, "dev").unwrap(),
        ResourceLimits::new(1.0, 64 << 20, 64).unwrap(),
    );
    for (name, remove) in cases {
        let engine = fake();
        engine.add_image(&image);
        engine.set_capabilities(remove);
        let error = engine.create(&spec).await.unwrap_err();
        assert_eq!(error, EngineError::Unsupported(name));
        assert!(engine.objects().0.is_empty());
    }
}
