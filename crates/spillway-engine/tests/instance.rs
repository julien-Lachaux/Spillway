//! The instance a runner starts for end-to-end tests (`specs/spec-runner-e2e.md`), against
//! `FakeEngine` and a fake runner.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use spillway_engine::instance::{
    remove, start, test_image, Command, Host, Instance, Plan, Removal, RunKind, StartError,
};
use spillway_engine::posture::MountRules;
use spillway_engine::testing::{FakeContainer, FakeEngine, Op};
use spillway_engine::{
    ContainerPosture, ContainerState, EngineError, NetworkName, ObservedLimits, ObservedMount,
    ResourceLimits, WorkspaceNames, LABEL_WORKSPACE,
};

const GRACE: Duration = Duration::from_secs(1);
const NETWORK: &str = "ws-run-t1-edge";

fn fake() -> Arc<FakeEngine> {
    Arc::new(FakeEngine::new(NetworkName::new("edge").unwrap()))
}

fn limits() -> ResourceLimits {
    ResourceLimits::new(1.0, 512 << 20, 256).unwrap()
}

fn argv(words: &[&str]) -> Vec<String> {
    words.iter().map(ToString::to_string).collect()
}

fn names(slugs: &[&str]) -> Vec<WorkspaceNames> {
    slugs
        .iter()
        .map(|s| WorkspaceNames::new(*s).unwrap())
        .collect()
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

/// The web container a well-behaved `up` starts.
fn web() -> FakeContainer {
    let mut web = FakeContainer::running("ws-run-t1-web", safe());
    web.networks = vec![NETWORK.into()];
    web
}

#[derive(Default)]
struct Log {
    steps: Vec<String>,
    variables: Vec<(String, String)>,
    records: Vec<String>,
}

/// A runner: `up` starts `containers` in the engine.
struct Runner {
    engine: Arc<FakeEngine>,
    containers: Vec<FakeContainer>,
    refused: Option<Command>,
    failing: Option<&'static str>,
    no_record: bool,
    log: Mutex<Log>,
}

impl Runner {
    fn new(engine: &Arc<FakeEngine>, containers: Vec<FakeContainer>) -> Self {
        Self {
            engine: engine.clone(),
            containers,
            refused: None,
            failing: None,
            no_record: false,
            log: Mutex::default(),
        }
    }

    fn steps(&self) -> Vec<String> {
        self.log.lock().unwrap().steps.clone()
    }

    fn records(&self) -> Vec<String> {
        self.log.lock().unwrap().records.clone()
    }

    fn step(&self, step: impl Into<String>) {
        self.log.lock().unwrap().steps.push(step.into());
    }
}

#[async_trait]
impl Host for Runner {
    fn approved(&self, command: Command, _argv: &[String]) -> Result<(), String> {
        self.step(format!("approved {command:?}"));
        match self.refused {
            Some(refused) if refused == command => Err("command_not_approved".into()),
            _ => Ok(()),
        }
    }

    fn record(&self, instance: &Instance) -> Result<(), String> {
        if self.no_record {
            return Err("disk full".into());
        }
        self.step("record");
        let slug = instance.names().slug().to_string();
        self.log.lock().unwrap().records.push(slug);
        Ok(())
    }

    fn forget(&self, instance: &Instance) -> Result<(), String> {
        self.step("forget");
        let mut log = self.log.lock().unwrap();
        log.records.retain(|r| r != instance.names().slug());
        Ok(())
    }

    async fn run(&self, argv: &[String], variables: &[(&str, String)]) -> Result<(), String> {
        let name = argv[0].as_str();
        self.step(format!("run {name}"));
        self.log.lock().unwrap().variables = variables
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        if name == "up" {
            for container in &self.containers {
                self.engine.add_container(container.clone()).unwrap();
            }
        }
        match self.failing {
            Some(failing) if failing == name => Err(format!("{name} exited with status 1")),
            _ => Ok(()),
        }
    }
}

struct Commands {
    up: Vec<String>,
    down: Vec<String>,
    limits: ResourceLimits,
}

impl Commands {
    fn new() -> Self {
        Self {
            up: argv(&["up"]),
            down: argv(&["down"]),
            limits: limits(),
        }
    }

    fn plan(&self) -> Plan<'_> {
        Plan {
            environment: "runner-1",
            up: &self.up,
            down: Some(&self.down),
            limits: &self.limits,
        }
    }
}

fn instance() -> Instance {
    Instance::new("t1", &[]).unwrap()
}

async fn started(runner: &Runner) -> Result<(), StartError> {
    let commands = Commands::new();
    let rules = {
        let mut rules = MountRules::default();
        rules.forbid("/home/agent/runq", "the runner's folder");
        rules
    };
    start(
        runner.engine.as_ref(),
        runner,
        &instance(),
        commands.plan(),
        &[],
        &rules,
        GRACE,
    )
    .await
    .map(|_| ())
}

async fn removed(runner: &Runner, others: &[WorkspaceNames]) -> Removal {
    let commands = Commands::new();
    remove(
        runner.engine.as_ref(),
        runner,
        &instance(),
        commands.plan(),
        others,
        GRACE,
    )
    .await
    .unwrap()
}

fn empty(engine: &FakeEngine) -> bool {
    engine.objects() == (vec![], vec![], vec![])
}

#[test]
fn an_instance_is_named_after_its_task_and_takes_no_other_slug() {
    let found = instance();
    assert_eq!(found.names().slug(), "run-t1");
    assert_eq!(found.task(), "t1");
    assert_eq!(found.network().as_str(), NETWORK);
    assert_eq!(found.url(), "http://ws-run-t1-web");
    for taken in ["run-t1", "run-t1-web"] {
        let error = Instance::new("t1", &names(&[taken])).unwrap_err();
        assert_eq!(error.variant(), "conflict", "{taken}");
    }
    assert!(Instance::new("t1-web", &names(&["run-t1"])).is_err());
    assert!(Instance::new("t1", &names(&["run-t12", "demo"])).is_ok());
    for bad in ["", "A", "a_b", "-", &"a".repeat(50)] {
        assert!(Instance::new(bad, &[]).is_err(), "{bad:?}");
    }
    // A damaged record never names a workspace.
    for bad in ["demo", "run-", "run"] {
        assert!(Instance::recorded(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn the_commands_receive_the_address_and_the_limits() {
    let variables = instance().variables("runner-1", &limits());
    let get = |key: &str| {
        let found = variables.iter().find(|(k, _)| *k == key);
        found.map(|(_, v)| v.as_str()).unwrap()
    };
    assert_eq!(get("SPILLWAY_WORKSPACE_SLUG"), "run-t1");
    assert_eq!(get("SPILLWAY_WORKSPACE_NAME"), "ws-run-t1");
    assert_eq!(get("SPILLWAY_WORKSPACE_HOST"), "ws-run-t1-web");
    assert_eq!(get("SPILLWAY_WORKSPACE_URL"), "http://ws-run-t1-web");
    assert_eq!(get("SPILLWAY_EDGE_NETWORK"), NETWORK);
    assert_eq!(get("SPILLWAY_CONTAINER_CPUS"), "1");
    assert_eq!(get("SPILLWAY_CONTAINER_MEMORY"), "512m");
    assert_eq!(get("SPILLWAY_CONTAINER_PIDS"), "256");
    assert!(get("SPILLWAY_CONTAINER_CAPABILITIES").contains("NET_BIND_SERVICE"));
    assert_eq!(variables.len(), 10);
}

#[tokio::test]
async fn a_run_starts_the_instance_then_leaves_nothing() {
    let engine = fake();
    let mut app = web();
    app.volumes = vec!["ws-run-t1_data".into()];
    engine.add_volume("ws-run-t1_data", &[]).unwrap();
    let runner = Runner::new(&engine, vec![app]);

    started(&runner).await.unwrap();
    assert_eq!(
        runner.steps(),
        ["approved Down", "approved Up", "record", "run up"]
    );
    assert_eq!(runner.records(), ["run-t1"]);
    assert_eq!(engine.objects().1, [NETWORK]);

    let removal = removed(&runner, &[]).await;
    assert!(removal.is_complete(), "{removal:?}");
    assert!(empty(&engine));
    assert!(runner.records().is_empty());
    assert_eq!(runner.steps()[4..], ["approved Down", "run down", "forget"]);
    // Repeated: nothing to do, nothing fails.
    assert!(removed(&runner, &[]).await.is_complete());
}

#[tokio::test]
async fn nothing_is_created_without_approval_or_record() {
    for refused in [Command::Up, Command::Down] {
        let engine = fake();
        let mut runner = Runner::new(&engine, vec![web()]);
        runner.refused = Some(refused);
        let error = started(&runner).await.unwrap_err();
        assert!(matches!(error, StartError::NotApproved(_)), "{error}");
        assert!(empty(&engine) && runner.records().is_empty());
        assert!(!runner.steps().iter().any(|s| s.starts_with("run ")));
    }
    let engine = fake();
    let mut runner = Runner::new(&engine, vec![web()]);
    runner.no_record = true;
    let error = started(&runner).await.unwrap_err();
    assert!(matches!(error, StartError::Record(_)), "{error}");
    assert!(empty(&engine));
}

#[tokio::test]
async fn a_down_no_longer_approved_is_not_run_and_the_removal_goes_on() {
    let engine = fake();
    let mut runner = Runner::new(&engine, vec![web()]);
    started(&runner).await.unwrap();
    runner.refused = Some(Command::Down);
    let removal = removed(&runner, &[]).await;
    assert!(removal.down_failure.is_some() && removal.is_complete());
    assert!(!runner.steps().contains(&"run down".to_string()));
    assert!(empty(&engine));
}

#[tokio::test]
async fn a_violation_stops_the_containers_and_fails_the_start() {
    let engine = fake();
    let mut privileged = web();
    privileged.posture.privileged = true;
    let runner = Runner::new(&engine, vec![privileged]);
    let error = started(&runner).await.unwrap_err();
    assert!(matches!(error, StartError::Posture(_)), "{error}");
    assert!(error.to_string().contains("posture_violation"), "{error}");
    assert!(engine.calls().iter().any(|c| c.op == Op::Stop));
    assert!(removed(&runner, &[]).await.is_complete());
    assert!(empty(&engine));
}

#[tokio::test]
async fn the_runners_folders_cannot_be_mounted() {
    let engine = fake();
    let mut mounting = web();
    mounting.posture.mounts = vec![ObservedMount::Path {
        paths: vec!["/home/agent/runq/queue".into()],
        writable: false,
    }];
    let runner = Runner::new(&engine, vec![mounting]);
    let error = started(&runner).await.unwrap_err();
    assert!(matches!(error, StartError::Posture(_)), "{error}");
}

#[tokio::test]
async fn a_failed_up_is_still_audited_and_removed() {
    let engine = fake();
    let mut privileged = web();
    privileged.posture.privileged = true;
    let mut runner = Runner::new(&engine, vec![privileged]);
    runner.failing = Some("up");
    // The violation is reported before the failure of the command.
    let error = started(&runner).await.unwrap_err();
    assert!(matches!(error, StartError::Posture(_)), "{error}");

    let engine = fake();
    let mut runner = Runner::new(&engine, vec![web()]);
    runner.failing = Some("up");
    let error = started(&runner).await.unwrap_err();
    assert!(matches!(error, StartError::Up(_)), "{error}");
    assert!(engine.calls().iter().any(|c| c.op == Op::Inspect));
    assert!(removed(&runner, &[]).await.is_complete());
    assert!(empty(&engine) && runner.records().is_empty());
}

#[tokio::test]
async fn the_application_must_be_on_the_instances_network() {
    let mut elsewhere = web();
    elsewhere.networks = vec!["edge".into()];
    let mut stopped = web();
    stopped.state = ContainerState::Exited;
    for containers in [vec![elsewhere], vec![stopped], vec![]] {
        let engine = fake();
        let runner = Runner::new(&engine, containers);
        let error = started(&runner).await.unwrap_err();
        assert_eq!(error, StartError::NotServed);
        assert!(removed(&runner, &[]).await.is_complete());
    }
    // An alias serves as well as a name.
    let engine = fake();
    let mut proxy = FakeContainer::running("ws-run-t1-front", safe());
    proxy.networks = vec![NETWORK.into()];
    proxy.posture.network_names = vec!["ws-run-t1-web".into()];
    started(&Runner::new(&engine, vec![proxy])).await.unwrap();
}

#[tokio::test]
async fn the_record_stays_while_something_is_left() {
    let engine = fake();
    let runner = Runner::new(&engine, vec![web()]);
    started(&runner).await.unwrap();
    let stuck = EngineError::Runtime {
        message: "stuck".into(),
    };
    engine.fail_next(Op::Remove, Some("ws-run-t1-web"), stuck);
    let removal = removed(&runner, &[]).await;
    assert!(!removal.is_complete());
    assert_eq!(runner.records(), ["run-t1"]);
    // As a runner does after a restart, without the checkout.
    let found = Instance::recorded(&runner.records()[0]).unwrap();
    let commands = Commands::new();
    let plan = Plan {
        down: None,
        ..commands.plan()
    };
    let removal = remove(engine.as_ref(), &runner, &found, plan, &[], GRACE)
        .await
        .unwrap();
    assert!(removal.is_complete(), "{removal:?}");
    assert!(empty(&engine) && runner.records().is_empty());
}

#[tokio::test]
async fn a_container_labelled_for_another_is_stopped_and_kept() {
    let engine = fake();
    let mut other = FakeContainer::running("ws-run-t1-db", safe());
    other.networks = vec![NETWORK.into()];
    other
        .labels
        .insert(LABEL_WORKSPACE.into(), "somewhere".into());
    let runner = Runner::new(&engine, vec![web(), other]);
    started(&runner).await.unwrap();
    let removal = removed(&runner, &[]).await;
    assert_eq!(removal.kept.len(), 1);
    assert!(!removal.is_complete());
    assert_eq!(runner.records(), ["run-t1"]);
    assert_eq!(engine.objects().0, ["ws-run-t1-db"]);
    let stopped =
        |c: &spillway_engine::testing::FakeCall| c.op == Op::Stop && c.target == "ws-run-t1-db";
    assert!(engine.calls().iter().any(stopped));
}

#[tokio::test]
async fn other_instances_and_workspaces_are_left_alone() {
    let engine = fake();
    for name in ["ws-run-t12-web", "ws-demo-web"] {
        engine
            .add_container(FakeContainer::running(name, safe()))
            .unwrap();
    }
    engine.add_network("ws-run-t12-edge", &[]).unwrap();
    engine.add_network("edge", &[]).unwrap();
    let runner = Runner::new(&engine, vec![web()]);
    started(&runner).await.unwrap();
    assert!(removed(&runner, &names(&["run-t12", "demo"]))
        .await
        .is_complete());
    let (containers, networks, _) = engine.objects();
    assert_eq!(containers, ["ws-demo-web", "ws-run-t12-web"]);
    assert_eq!(networks, ["edge", "ws-run-t12-edge"]);
}

#[test]
fn a_run_is_end_to_end_only_when_its_request_says_so() {
    assert_eq!(RunKind::default(), RunKind::Command);
    assert_eq!(RunKind::from_name("command"), Some(RunKind::Command));
    assert_eq!(RunKind::from_name("e2e"), Some(RunKind::EndToEnd));
    for unknown in ["", "E2E", "npx playwright test"] {
        assert_eq!(RunKind::from_name(unknown), None, "{unknown:?}");
    }
}

#[test]
fn the_tests_need_an_image_pinned_by_digest() {
    let pinned = format!("docker.io/library/node:22@sha256:{}", "a".repeat(64));
    assert_eq!(test_image(Some(&pinned)).unwrap().as_str(), pinned);
    for declared in [
        None,
        Some("docker.io/library/node:22"),
        Some("docker.io/library/node"),
        Some("node@sha256:abc"),
        Some("to-be-decided"),
    ] {
        let message = test_image(declared).expect_err("refused").to_string();
        assert!(message.contains("runs.image"), "{message}");
    }
}
