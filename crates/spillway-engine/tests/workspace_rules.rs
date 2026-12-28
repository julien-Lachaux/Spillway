//! What `spillway-env` relies on, against `FakeEngine`: cleanup, audit, stats, logs.

use std::time::Duration;

use spillway_engine::posture::{self, MountRules, Violation};
use spillway_engine::testing::{FakeContainer, FakeEngine, Op};
use spillway_engine::workspace::{self, Scope};
use spillway_engine::{
    Capabilities, CapabilityName, ContainerEngine, ContainerId, ContainerInfo, ContainerName,
    ContainerPosture, ContainerSpec, ContainerState, DeclaredLimits, EngineError, ImageRef, Labels,
    LogQuery, NetworkName, ObjectKind, ObservedLimits, ObservedMount, PublishedPort,
    ResourceLimits, Selector, Timestamp, WorkspaceNames, LABEL_KIND, LABEL_WORKSPACE,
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
    let report = workspace::audit(
        &engine,
        &scope("demo", &[]),
        &applicable(),
        GRACE,
        &MountRules::default(),
    )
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

fn add_restarting(engine: &FakeEngine, name: &str) {
    let mut posture = safe();
    posture.restarts = true;
    engine
        .add_container(FakeContainer::running(name, posture))
        .unwrap();
}

async fn audit_demo(engine: &FakeEngine) -> workspace::AuditReport {
    let scope = scope("demo", &[]);
    let rules = MountRules::default();
    workspace::audit(engine, &scope, &applicable(), GRACE, &rules)
        .await
        .unwrap()
}

async fn running(engine: &FakeEngine) -> Vec<String> {
    let listed = engine.list_containers(&Selector::all()).await.unwrap();
    listed
        .iter()
        .filter(|c| c.state == ContainerState::Running)
        .map(|c| c.name.to_string())
        .collect()
}

fn policy_and_stops(engine: &FakeEngine) -> Vec<(Op, String)> {
    let calls = engine.calls().into_iter();
    calls
        .filter(|c| matches!(c.op, Op::DisableRestart | Op::Stop))
        .map(|c| (c.op, c.target))
        .collect()
}

#[tokio::test]
async fn a_restart_policy_is_removed_before_the_stop_so_nothing_comes_back() {
    let engine = fake();
    add(&engine, "ws-demo-web");
    add_restarting(&engine, "ws-demo-db");
    let report = audit_demo(&engine).await;
    assert_eq!(
        report.error_message().unwrap(),
        "posture_violation: ws-demo-db: has a restart policy (criterion 12)"
    );
    assert!(report.restart_failures.is_empty());
    let db = |op| (op, "ws-demo-db".to_string());
    let web = (Op::Stop, "ws-demo-web".to_string());
    assert_eq!(
        policy_and_stops(&engine),
        [db(Op::DisableRestart), db(Op::Stop), web]
    );
    engine.apply_restart_policies();
    assert!(running(&engine).await.is_empty());
}

#[tokio::test]
async fn a_restart_policy_that_cannot_be_removed_is_reported_and_the_stop_still_happens() {
    let engine = fake();
    add_restarting(&engine, "ws-demo-db");
    engine.fail_next(Op::DisableRestart, None, runtime("unknown flag"));
    let report = audit_demo(&engine).await;
    assert_eq!(report.restart_failures.len(), 1);
    assert_eq!(report.stopped.len(), 1);
    // What the report warns of.
    engine.apply_restart_policies();
    assert_eq!(running(&engine).await, ["ws-demo-db"]);
}

#[tokio::test]
async fn a_container_that_cannot_be_inspected_loses_its_restart_policy_too() {
    let engine = fake();
    add_restarting(&engine, "ws-demo-db");
    engine.fail_next(Op::Inspect, Some("ws-demo-db"), runtime("no"));
    let report = audit_demo(&engine).await;
    assert!(report.violated());
    engine.apply_restart_policies();
    assert!(running(&engine).await.is_empty());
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
    let report = workspace::audit(
        &engine,
        &scope,
        &applicable(),
        GRACE,
        &MountRules::default(),
    )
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
    let report = workspace::audit(&engine, &scope, &limits, GRACE, &MountRules::default())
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
    let report = workspace::audit(
        &engine,
        &scope("demo", &[]),
        &applicable(),
        GRACE,
        &MountRules::default(),
    )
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
    let report = workspace::audit(&engine, &demo, &applicable(), GRACE, &MountRules::default())
        .await
        .unwrap();
    // The names of a longer workspace begin like ours: audited too.
    let audited = [
        "custom-name",
        "ws-demo-2-web",
        "ws-demo-infra",
        "ws-demo-moved",
    ];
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
    let report = workspace::audit(
        &engine,
        &scope,
        &applicable(),
        GRACE,
        &MountRules::default(),
    )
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
    let report = workspace::audit(
        &engine,
        &scope,
        &applicable(),
        GRACE,
        &MountRules::default(),
    )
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

// --- Names of other workspaces ----------------------------------------------

/// A container on the shared network, known there by `aliases` on top of its name.
fn on_edge(name: &str, aliases: &[&str]) -> FakeContainer {
    let mut posture = safe();
    posture.network_names = aliases.iter().map(ToString::to_string).collect();
    let mut container = FakeContainer::running(name, posture);
    container.networks = vec!["edge".into()];
    container
}

async fn audit_of(
    engine: &FakeEngine,
    slug: &str,
    others: &[&str],
    rules: &MountRules,
) -> workspace::AuditReport {
    workspace::audit(engine, &scope(slug, others), &applicable(), GRACE, rules)
        .await
        .unwrap()
}

fn names_of(report: &workspace::AuditReport) -> (Vec<&str>, Vec<&str>) {
    (
        report
            .findings
            .iter()
            .map(|f| f.container.as_str())
            .collect(),
        report.stopped.iter().map(ContainerName::as_str).collect(),
    )
}

#[tokio::test]
async fn a_container_must_not_take_the_name_of_another_workspace() {
    // Its alias, in any case and with a final dot, on any network.
    for alias in ["ws-other-web", "WS-Other-Web", "ws-other-web.", "ws-other"] {
        let engine = fake();
        engine
            .add_container(on_edge("ws-demo-web", &[alias]))
            .unwrap();
        let report = audit_of(&engine, "demo", &["other"], &MountRules::default()).await;
        let message = report.error_message().expect(alias);
        assert!(message.contains("of workspace other"), "{message}");
        assert_eq!(names_of(&report).1, ["ws-demo-web"], "{alias}");
    }
    // A slug that extends this one.
    let engine = fake();
    engine
        .add_container(on_edge("ws-demo-web", &["ws-demo-2-web"]))
        .unwrap();
    assert!(
        audit_of(&engine, "demo", &["demo-2"], &MountRules::default())
            .await
            .violated()
    );
    // A container labelled for this workspace and named for another.
    let engine = fake();
    let mut named = on_edge("ws-other-web", &[]);
    named.labels = [(LABEL_WORKSPACE.to_string(), "demo".to_string())].into();
    engine.add_container(named).unwrap();
    assert!(
        audit_of(&engine, "demo", &["other"], &MountRules::default())
            .await
            .violated()
    );
}

#[tokio::test]
async fn its_own_names_and_neutral_ones_are_fine() {
    let engine = fake();
    engine
        .add_container(on_edge(
            "ws-demo-web",
            &[
                "ws-demo-web",
                "web",
                "ws-server",
                "ws-demo-2-web",
                "0123456789ab",
            ],
        ))
        .unwrap();
    // Neighbours that keep to their own names, and the proxy.
    engine
        .add_container(on_edge("ws-other-web", &["ws-other-web", "web"]))
        .unwrap();
    engine.add_container(on_edge("traefik", &[])).unwrap();
    let report = audit_of(&engine, "demo", &["other"], &MountRules::default()).await;
    assert!(!report.violated(), "{report:?}");
}

#[tokio::test]
async fn every_container_on_the_shared_network_is_looked_at() {
    // Another workspace's container, or one of nobody, takes this workspace's name.
    for intruder in ["ws-other-web", "helper"] {
        let engine = fake();
        engine.add_container(on_edge("ws-demo-web", &[])).unwrap();
        engine
            .add_container(on_edge(intruder, &["ws-demo-web"]))
            .unwrap();
        let report = audit_of(&engine, "demo", &["other"], &MountRules::default()).await;
        let message = report.error_message().expect(intruder);
        assert!(message.starts_with("posture_violation: "), "{message}");
        assert!(message.contains(intruder), "{message}");
        let (found, mut stopped) = names_of(&report);
        stopped.sort_unstable();
        let mut expected = vec![intruder, "ws-demo-web"];
        expected.sort_unstable();
        assert_eq!((found, stopped), (vec![intruder], expected));
    }
    // A container of nobody takes the name of another workspace: the command may have made it.
    let engine = fake();
    engine
        .add_container(on_edge("helper", &["ws-other-web"]))
        .unwrap();
    let report = audit_of(&engine, "demo", &["other"], &MountRules::default()).await;
    assert_eq!(names_of(&report), (vec!["helper"], vec!["helper"]));
    // Stopped, it no longer answers to the name.
    let again = audit_of(&engine, "demo", &["other"], &MountRules::default()).await;
    assert!(!again.violated(), "{again:?}");
    // Off the shared network, or another workspace's own business.
    let engine = fake();
    let mut off = on_edge("helper", &["ws-demo-web"]);
    off.networks = vec!["private".into()];
    engine.add_container(off).unwrap();
    engine
        .add_container(on_edge("ws-other-web", &["ws-third-web"]))
        .unwrap();
    let report = audit_of(&engine, "demo", &["other", "third"], &MountRules::default()).await;
    assert!(!report.violated(), "{report:?}");
}

#[tokio::test]
async fn a_stopped_intruder_does_not_hold_the_name() {
    let engine = fake();
    let mut gone = on_edge("helper", &["ws-demo-web"]);
    gone.state = ContainerState::Exited;
    engine.add_container(gone).unwrap();
    assert!(!audit_of(&engine, "demo", &[], &MountRules::default())
        .await
        .violated());
}

// --- Mounts ------------------------------------------------------------------

fn mounting(name: &str, mounts: Vec<ObservedMount>) -> FakeContainer {
    let mut posture = safe();
    posture.mounts = mounts;
    FakeContainer::running(name, posture)
}

fn path(path: &str, writable: bool) -> ObservedMount {
    ObservedMount::Path {
        paths: vec![path.into()],
        writable,
    }
}

fn volume(name: &str, labels: &[(&str, &str)]) -> ObservedMount {
    ObservedMount::Volume {
        writable: true,
        name: name.into(),
        labels: labels
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        unknown_options: Vec::new(),
    }
}

fn read_only(name: &str) -> ObservedMount {
    ObservedMount::Volume {
        name: name.into(),
        labels: Default::default(),
        unknown_options: Vec::new(),
        writable: false,
    }
}

/// As the engine names a volume that was given no name.
const ANONYMOUS: &str = "0f1e2d3c4b5a69780f1e2d3c4b5a69780f1e2d3c4b5a69780f1e2d3c4b5a6978";

fn rules() -> MountRules {
    let mut rules = MountRules::default();
    rules.forbid("/home/a/.ssh", "the SSH folder of the account");
    rules.forbid("/run", "a runtime folder of the environment");
    rules.forbid("/home/a/spillway", "a Spillway folder");
    rules.allow("/home/a/spillway/demo/worktrees/demo");
    rules.allow_read_only("/home/a/spillway/shop/context");
    rules.warn_only(
        "/home/a/spillway/demo/repo/.git",
        "the Git folder of the clone",
    );
    rules
}

#[tokio::test]
async fn protected_folders_cannot_be_mounted_even_read_only() {
    for source in [
        "/home/a/.ssh",
        "/home/a/.ssh/config.d/key",
        "/home/a",
        "/",
        "/run",
        "/run/user/1000/bus",
        "/home/a/spillway",
        "/home/a/spillway/demo/repo",
        "/home/a/spillway/other/repo/.git",
        "/home/a/spillway/demo/repo/.git/../../../other",
        "/home/a/spillway/demo/worktrees/demo-2",
        "/home/a/spillway/demo/worktrees",
        "/home/a/spillway/shop/context/../../demo",
    ] {
        for writable in [true, false] {
            let engine = fake();
            let web = mounting("ws-demo-web", vec![path(source, writable)]);
            engine.add_container(web).unwrap();
            let report = audit_of(&engine, "demo", &[], &rules()).await;
            let message = report.error_message().expect(source);
            assert!(message.contains(source), "{message}");
            assert!(message.contains("(criterion 11)"), "{message}");
            assert_eq!(names_of(&report).1, ["ws-demo-web"]);
        }
    }
}

#[tokio::test]
async fn what_spillway_adds_and_ordinary_folders_are_fine() {
    let engine = fake();
    let web = mounting(
        "ws-demo-web",
        vec![
            path("/home/a/spillway/demo/worktrees/demo", true),
            path("/home/a/spillway/demo/worktrees/demo/src", false),
            path("/home/a/spillway/shop/context", false),
            path("/home/a/.sshx", false),
            path("/srv/data", false),
            path("tmpfs", true),
        ],
    );
    engine.add_container(web).unwrap();
    let report = audit_of(&engine, "demo", &[], &rules()).await;
    assert!(!report.violated(), "{report:?}");
    // The shared context of a group is mounted read-only only.
    let engine = fake();
    let web = mounting(
        "ws-demo-web",
        vec![path("/home/a/spillway/shop/context", true)],
    );
    engine.add_container(web).unwrap();
    assert!(audit_of(&engine, "demo", &[], &rules()).await.violated());
}

#[tokio::test]
async fn every_path_of_a_mount_is_judged() {
    let engine = fake();
    let link = ObservedMount::Path {
        paths: vec![
            "/home/a/spillway/demo/worktrees/demo/keys".into(),
            "/home/a/.ssh".into(),
        ],
        writable: false,
    };
    engine
        .add_container(mounting("ws-demo-web", vec![link]))
        .unwrap();
    assert!(audit_of(&engine, "demo", &[], &rules()).await.violated());
}

#[tokio::test]
async fn the_volume_of_another_workspace_cannot_be_mounted() {
    for foreign in [
        volume("ws-other_data", &[]),
        volume("custom", &[(LABEL_WORKSPACE, "other")]),
        volume("ws-demo-2_data", &[]),
        volume("ws-other_data", &[(LABEL_WORKSPACE, "demo")]),
    ] {
        let engine = fake();
        engine
            .add_container(mounting("ws-demo-web", vec![foreign.clone()]))
            .unwrap();
        let report = audit_of(
            &engine,
            "demo",
            &["other", "demo-2"],
            &MountRules::default(),
        )
        .await;
        let message = report.error_message().expect("refused");
        assert!(message.contains("volume"), "{foreign:?}: {message}");
    }
    let engine = fake();
    let own = vec![
        volume("ws-demo_data", &[]),
        volume("cache", &[(LABEL_WORKSPACE, "demo")]),
        volume(ANONYMOUS, &[]),
        read_only("unclaimed"),
    ];
    engine.add_container(mounting("ws-demo-web", own)).unwrap();
    let report = audit_of(&engine, "demo", &["other"], &MountRules::default()).await;
    assert!(!report.violated(), "{report:?}");
}

#[tokio::test]
async fn a_volume_that_another_workspaces_container_mounts_is_its_own() {
    let engine = fake();
    // An anonymous volume is of the workspace whose container made it.
    let mut theirs = mounting("ws-other-db", vec![volume(ANONYMOUS, &[])]);
    theirs.state = ContainerState::Exited;
    engine.add_container(theirs).unwrap();
    engine
        .add_container(mounting("ws-demo-web", vec![volume(ANONYMOUS, &[])]))
        .unwrap();
    let report = audit_of(&engine, "demo", &["other"], &MountRules::default()).await;
    let message = report.error_message().expect("refused");
    assert!(
        message.contains(ANONYMOUS) && message.contains("other"),
        "{message}"
    );
    assert_eq!(names_of(&report).1, ["ws-demo-web"]);
    // The owner by name keeps it, whoever else mounts it.
    let engine = fake();
    for name in ["ws-other-db", "ws-demo-web"] {
        engine
            .add_container(mounting(name, vec![volume("ws-demo_data", &[])]))
            .unwrap();
    }
    assert!(
        !audit_of(&engine, "demo", &["other"], &MountRules::default())
            .await
            .violated()
    );
}

#[tokio::test]
async fn a_neighbour_that_cannot_be_inspected_fails_closed() {
    let engine = fake();
    engine.add_container(on_edge("helper", &[])).unwrap();
    engine.fail_next(Op::Inspect, None, runtime("no answer"));
    let report = audit_of(&engine, "demo", &[], &MountRules::default()).await;
    assert!(report.violated(), "{report:?}");
    assert!(report.stopped.is_empty(), "nothing proves it is at fault");
}

#[tokio::test]
async fn a_later_borrower_does_not_take_a_volume_from_its_owner() {
    let engine = fake();
    engine
        .add_container(mounting("ws-demo-db", vec![volume(ANONYMOUS, &[])]))
        .unwrap();
    // Refused and stopped since, but still there.
    let mut borrower = mounting("ws-other-web", vec![volume(ANONYMOUS, &[])]);
    borrower.state = ContainerState::Exited;
    engine.add_container(borrower).unwrap();
    let report = audit_of(&engine, "demo", &["other"], &MountRules::default()).await;
    assert!(!report.violated(), "{report:?}");
    // The borrower is told who holds it.
    let report = audit_of(&engine, "other", &["demo"], &MountRules::default()).await;
    let message = report.error_message().expect("refused");
    assert!(message.contains("ws-demo-db"), "{message}");
}

#[tokio::test]
async fn the_git_folder_of_the_clone_warns_and_is_refused_when_writable() {
    for writable in [true, false] {
        for source in [
            "/home/a/spillway/demo/repo/.git",
            "/home/a/spillway/demo/repo/.git/objects",
        ] {
            let engine = fake();
            let web = mounting("ws-demo-web", vec![path(source, writable)]);
            engine.add_container(web).unwrap();
            let report = audit_of(&engine, "demo", &[], &rules()).await;
            let lines = report.shared_warnings();
            if writable {
                let message = report.error_message().expect("refused");
                assert!(
                    message.contains(&format!("can write to {source}")),
                    "{message}"
                );
                assert_eq!(names_of(&report).1, ["ws-demo-web"]);
                assert!(lines.is_empty(), "{lines:?}");
                continue;
            }
            assert!(!report.violated(), "{report:?}");
            assert!(report.stopped.is_empty());
            assert_eq!(lines.len(), 1, "{lines:?}");
            assert!(
                lines[0].starts_with("shared_mount: ws-demo-web: "),
                "{lines:?}"
            );
            assert!(lines[0].contains(source), "{lines:?}");
        }
    }
    // A link to a protected folder is still refused.
    let engine = fake();
    let link = ObservedMount::Path {
        paths: vec![
            "/home/a/spillway/demo/repo/.git/keys".into(),
            "/home/a/.ssh".into(),
        ],
        writable: false,
    };
    engine
        .add_container(mounting("ws-demo-web", vec![link]))
        .unwrap();
    assert!(audit_of(&engine, "demo", &[], &rules()).await.violated());
}

#[tokio::test]
async fn a_container_cannot_write_outside_its_workspace() {
    let worktree = "/home/a/spillway/demo/worktrees/demo";
    let link = |to: &str| ObservedMount::Path {
        paths: vec![format!("{worktree}/link").into(), to.into()],
        writable: true,
    };
    for (mount, part) in [
        (path("/srv/data", true), "can write to /srv/data"),
        (path("/tmp", true), "can write to /tmp"),
        (link("/srv/data"), "can write to /srv/data"),
        // Why a protected path is refused comes first.
        (link("/home/a/.ssh"), "the SSH folder"),
        (
            volume("npm-cache", &[]),
            "can write to the volume npm-cache",
        ),
    ] {
        let engine = fake();
        engine
            .add_container(mounting("ws-demo-web", vec![mount]))
            .unwrap();
        let report = audit_of(&engine, "demo", &["other"], &rules()).await;
        let message = report.error_message().expect(part);
        assert!(message.contains(part), "{message}");
        assert!(message.contains("(criterion 11)"), "{message}");
        assert_eq!(names_of(&report).1, ["ws-demo-web"]);
    }
}

#[tokio::test]
async fn a_volume_shared_between_workspaces_only_warns_when_read_only() {
    let engine = fake();
    engine
        .add_container(mounting("ws-other-web", vec![volume("npm-cache", &[])]))
        .unwrap();
    engine
        .add_container(mounting("ws-demo-web", vec![read_only("npm-cache")]))
        .unwrap();
    let report = audit_of(&engine, "demo", &["other"], &MountRules::default()).await;
    assert!(!report.violated(), "{report:?}");
    assert!(report.stopped.is_empty());
    let lines = report.shared_warnings();
    assert_eq!(lines.len(), 1, "{lines:?}");
    for part in [
        "ws-demo-web",
        "npm-cache",
        "workspace other",
        "ws-other-web",
    ] {
        assert!(lines[0].contains(part), "{part}: {lines:?}");
    }
}

fn publishing(name: &str, port: u16) -> FakeContainer {
    let mut posture = safe();
    posture.published_ports = vec![PublishedPort {
        container: "80/tcp".into(),
        address: Some(posture::PUBLISH_ADDRESS.into()),
        port: Some(port),
    }];
    FakeContainer::running(name, posture)
}

#[tokio::test]
async fn a_workspace_publishes_only_the_ports_given_to_it() {
    let mut rules = MountRules::default();
    rules.allow_ports([20000]);
    rules.lend_ports("demo-2", [20001]);
    for (name, port, accepted) in [
        ("ws-demo-db", 20000, true),
        ("ws-demo-db", 20001, false),
        ("ws-demo-db", 20002, false),
        // A workspace whose names begin like this one's has its own ports.
        ("ws-demo-2-db", 20001, true),
        ("ws-demo-2-db", 20000, false),
        // The ports of this one are not given either.
        ("ws-demo-3-db", 20000, false),
    ] {
        let engine = fake();
        engine.add_container(publishing(name, port)).unwrap();
        let report = audit_of(&engine, "demo", &["demo-2", "demo-3"], &rules).await;
        assert_eq!(!report.violated(), accepted, "{name} {port}: {report:?}");
        if !accepted {
            let message = report.error_message().unwrap();
            assert!(message.contains(&format!("port {port}")), "{message}");
            assert!(message.contains("(criterion 5)"), "{message}");
            assert_eq!(names_of(&report).1, [name]);
        }
    }
    // Nothing given: nothing is published.
    let engine = fake();
    engine
        .add_container(publishing("ws-demo-db", 20000))
        .unwrap();
    let report = audit_of(&engine, "demo", &[], &MountRules::default()).await;
    assert!(report.violated());
}

/// `demo-2` is another workspace whose names begin like `demo`'s.
fn rules_with_demo_2() -> MountRules {
    let mut theirs = MountRules::default();
    theirs.forbid("/home/a/.ssh", "the SSH folder of the account");
    theirs.forbid("/home/a/spillway", "a Spillway folder");
    theirs.allow("/home/a/spillway/demo/worktrees/demo-2");
    let mut ours = rules();
    ours.lend("demo-2", theirs);
    ours
}

#[tokio::test]
async fn a_container_named_after_a_longer_workspace_is_audited_too() {
    let engine = fake();
    add(&engine, "ws-demo-web");
    let bad = mounting("ws-demo-2-web", vec![path("/home/a/.ssh", false)]);
    engine.add_container(bad).unwrap();
    let report = audit_of(&engine, "demo", &["demo-2"], &rules_with_demo_2()).await;
    assert!(report.violated(), "{report:?}");
    let message = report.error_message().unwrap();
    assert!(message.contains("ws-demo-2-web"), "{message}");
    assert_eq!(report.stopped.len(), 2, "{report:?}");
}

#[tokio::test]
async fn the_containers_of_a_longer_workspace_are_judged_as_its_own() {
    let engine = fake();
    add(&engine, "ws-demo-web");
    // Its worktree, its volume: nothing to refuse, and nothing to say.
    let theirs = mounting(
        "ws-demo-2-web",
        vec![
            path("/home/a/spillway/demo/worktrees/demo-2", true),
            volume("ws-demo-2_data", &[]),
        ],
    );
    engine.add_container(theirs).unwrap();
    let report = audit_of(&engine, "demo", &["demo-2"], &rules_with_demo_2()).await;
    assert!(!report.violated(), "{report:?}");
    assert!(report.findings.is_empty(), "{report:?}");

    // A violation of ours does not stop theirs, which broke nothing.
    let ours = mounting("ws-demo-api", vec![path("/home/a/.ssh", false)]);
    engine.add_container(ours).unwrap();
    let report = audit_of(&engine, "demo", &["demo-2"], &rules_with_demo_2()).await;
    let stopped: Vec<_> = report.stopped.iter().map(|n| n.as_str()).collect();
    assert_eq!(stopped, ["ws-demo-api", "ws-demo-web"]);
}

#[tokio::test]
async fn a_container_of_a_longer_workspace_takes_no_name_or_volume_of_another() {
    for posture in [
        {
            let mut p = safe();
            p.network_names = vec!["ws-demo-db".into()];
            p
        },
        {
            let mut p = safe();
            p.mounts = vec![volume("ws-demo_data", &[(LABEL_WORKSPACE, "demo")])];
            p
        },
    ] {
        let engine = fake();
        engine
            .add_container(FakeContainer::running("ws-demo-2-web", posture))
            .unwrap();
        let report = audit_of(&engine, "demo", &["demo-2"], &rules_with_demo_2()).await;
        assert!(report.violated(), "{report:?}");
    }
}

#[tokio::test]
async fn an_unknown_volume_option_only_warns() {
    let engine = fake();
    let odd = ObservedMount::Volume {
        name: "ws-demo_data".into(),
        labels: Default::default(),
        unknown_options: vec!["o=novelty".into()],
        writable: true,
    };
    engine
        .add_container(mounting("ws-demo-web", vec![odd]))
        .unwrap();
    let report = audit_of(&engine, "demo", &[], &rules()).await;
    assert!(!report.violated(), "{report:?}");
    let lines = report.shared_warnings();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("o=novelty"), "{lines:?}");
}
