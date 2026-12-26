//! The adapter against scripted answers: which commands it runs, and what it refuses to run.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use super::exec::{Lines, Output};
use super::*;
use crate::{
    ContainerName, Labels, Mount, NetworkAttachment, ObjectKind, ResourceLimits, Timestamp,
};

const INFO: &str = include_str!("../../tests/fixtures/info.json");
const VERSION: &str = include_str!("../../tests/fixtures/version.json");
const INSPECT: &str = include_str!("../../tests/fixtures/inspect.json");
const INSPECT_PROJECT: &str = include_str!("../../tests/fixtures/inspect-project.json");

/// `Ok(stdout)`, or `Err(stderr)` for a failed command.
type Answer = Result<String, String>;

#[derive(Default)]
struct Script {
    calls: Vec<Vec<String>>,
    /// Answers by command prefix, each used once, in order.
    answers: VecDeque<(&'static str, Answer)>,
}

#[derive(Clone)]
struct ScriptedExec {
    script: Arc<Mutex<Script>>,
    info: String,
    version: String,
}

impl ScriptedExec {
    fn answer(&self, args: &[String]) -> Answer {
        let line = args.join(" ");
        let mut script = self.script.lock().unwrap();
        script.calls.push(args.to_vec());
        if line.starts_with("info") {
            return Ok(self.info.clone());
        }
        if line.starts_with("version") {
            return Ok(self.version.clone());
        }
        let at = script
            .answers
            .iter()
            .position(|(prefix, _)| line.starts_with(prefix))
            .unwrap_or_else(|| panic!("unexpected command: {line}"));
        script.answers.remove(at).unwrap().1
    }
}

#[async_trait]
impl Exec for ScriptedExec {
    async fn run(&self, args: &[String], limit: Option<Duration>) -> Result<Output, EngineError> {
        match self.answer(args) {
            Err(text) if text == "TIMEOUT" => {
                assert!(limit.is_some());
                Err(EngineError::Timeout("scripted".into()))
            }
            Ok(stdout) => Ok(Output {
                success: true,
                stdout: stdout.into_bytes(),
                stderr: String::new(),
            }),
            Err(stderr) => Ok(Output {
                success: false,
                stdout: b"[]\n".to_vec(),
                stderr,
            }),
        }
    }

    async fn run_scope(&self, args: &[String], limit: Duration) -> Result<Output, EngineError> {
        let line = [&["systemd-run".to_string()], args].concat();
        self.run(&line, Some(limit)).await
    }

    async fn run_lines(
        &self,
        args: &[String],
        _limit: Duration,
        _tail: usize,
    ) -> Result<Lines, EngineError> {
        let split = |text: &str| text.lines().map(str::to_string).collect();
        Ok(match self.answer(args) {
            Ok(stdout) => Lines {
                success: true,
                stdout: split(&stdout),
                stderr: vec!["2026-12-21T21:21:42Z err".into()],
            },
            Err(stderr) => Lines {
                success: false,
                stdout: vec![],
                stderr: split(&stderr),
            },
        })
    }
}

fn engine_with(info: String, answers: Vec<(&'static str, Answer)>) -> (PodmanEngine, ScriptedExec) {
    let exec = ScriptedExec {
        script: Arc::new(Mutex::new(Script {
            calls: vec![],
            answers: answers.into(),
        })),
        info,
        version: VERSION.to_string(),
    };
    let config = PodmanConfig::new(NetworkName::new("edge").unwrap());
    (
        PodmanEngine::with_exec(config, Box::new(exec.clone())),
        exec,
    )
}

fn engine(answers: Vec<(&'static str, Answer)>) -> (PodmanEngine, ScriptedExec) {
    let profile = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/seccomp.json");
    let info = INFO.replace("/usr/share/containers/seccomp.json", profile);
    engine_with(info, answers)
}

/// The commands run, without the discovery ones.
fn commands(exec: &ScriptedExec) -> Vec<String> {
    let script = exec.script.lock().unwrap();
    script
        .calls
        .iter()
        .map(|c| c.join(" "))
        .filter(|c| !c.starts_with("info") && !c.starts_with("version"))
        .collect()
}

fn ok(text: &str) -> Answer {
    Ok(text.to_string())
}

fn fail(text: &str) -> Answer {
    Err(format!("Error: {text}"))
}

fn id() -> ContainerId {
    ContainerId::new("6e0ab36f1bb9f8c94256dbc60994d0d4a8c14f2fe715aff8d94c39533fe95ab2").unwrap()
}

fn spec() -> ContainerSpec {
    ContainerSpec::new(
        ContainerName::new("ws-demo-web").unwrap(),
        ImageRef::new("localhost/app").unwrap(),
        Labels::new(ObjectKind::Workspace, "dev").unwrap(),
        ResourceLimits::new(0.5, 64 << 20, 64).unwrap(),
    )
}

fn rootful() -> String {
    INFO.replace("\"rootless\": true", "\"rootless\": false")
}

#[test]
fn the_program_path_must_be_absolute() {
    let mut config = PodmanConfig::new(NetworkName::new("edge").unwrap());
    assert!(PodmanEngine::new(config.clone()).is_ok());
    config.program = "podman".into();
    assert!(PodmanEngine::new(config).is_err());
}

#[tokio::test]
async fn facts_are_read_once_and_check_reads_them_again() {
    let (engine, exec) = engine(vec![("network ls", ok("[]")), ("network ls", ok("[]"))]);
    engine.capabilities().await.unwrap();
    engine.capabilities().await.unwrap();
    assert_eq!(exec.script.lock().unwrap().calls.len(), 2);
    let checks = engine.check().await.unwrap();
    assert_eq!(exec.script.lock().unwrap().calls.len(), 5);
    let failed: Vec<_> = checks.iter().filter(|c| !c.ok).map(|c| &c.id).collect();
    assert_eq!(failed, ["edge-network"]);
}

#[tokio::test]
async fn an_engine_older_than_the_minimum_fails_the_check() {
    for (version, supported) in [
        ("4.9.4", false),
        ("5.0.3", false),
        ("unknown", false),
        ("5.1.0", true),
        ("6.0.0", true),
    ] {
        let (_, mut exec) = engine(vec![("network ls", ok("[]"))]);
        exec.version = VERSION.replace("5.4.2", version);
        let config = PodmanConfig::new(NetworkName::new("edge").unwrap());
        let engine = PodmanEngine::with_exec(config, Box::new(exec));
        let checks = engine.check().await.unwrap();
        let check = checks.iter().find(|c| c.id == "engine-version").unwrap();
        assert_eq!(check.ok, supported, "{version}");
        assert_eq!(
            check.message,
            format!("Podman {version}, 5.1 or later required")
        );
    }
}

#[tokio::test]
async fn a_rootful_engine_is_refused() {
    let (engine, exec) = engine_with(rootful(), vec![("network ls", ok("[]"))]);
    let checks = engine.check().await.unwrap();
    assert!(checks.iter().any(|c| c.id == "engine-rootless" && !c.ok));
    let error = engine.create(&spec()).await.unwrap_err();
    assert_eq!(error, EngineError::Unsupported(CapabilityName::Rootless));
    let image = ImageRef::new("localhost/app").unwrap();
    assert!(engine.start(&id()).await.is_err());
    assert!(engine
        .ensure_image(&image, PullPolicy::Always)
        .await
        .is_err());
    assert_eq!(commands(&exec), ["network ls --format json"]);
}

#[tokio::test]
async fn disabling_a_restart_policy_updates_the_container() {
    let (engine, exec) = engine(vec![("update", ok(""))]);
    engine.disable_restart(&id()).await.unwrap();
    let id = id().to_string();
    assert_eq!(
        exec.script.lock().unwrap().calls,
        [["update", "--restart=no", id.as_str()]]
    );
}

#[tokio::test]
async fn an_unreachable_engine_is_a_failed_check() {
    let (engine, _) = engine_with("not json".into(), vec![]);
    let checks = engine.check().await.unwrap();
    assert_eq!(checks.len(), 1);
    assert!(checks[0].id == "engine-reachable" && !checks[0].ok);
}

#[tokio::test]
async fn create_is_refused_before_any_command() {
    let without_dns = INFO.replace("/usr/lib/podman/aardvark-dns", "");
    let (engine, exec) = engine_with(without_dns, vec![]);
    let mut aliased = spec();
    aliased.networks = vec![NetworkAttachment {
        network: NetworkName::new("edge").unwrap(),
        aliases: vec![DnsLabel::new("web").unwrap()],
    }];
    assert_eq!(
        engine.create(&aliased).await,
        Err(EngineError::Unsupported(CapabilityName::NetworkAliases))
    );
    let mut missing_source = spec();
    missing_source.mounts = vec![Mount::Bind {
        source: "/nonexistent/project".into(),
        target: "/src".into(),
        read_only: true,
    }];
    let error = engine.create(&missing_source).await.unwrap_err();
    assert_eq!(error.variant(), "invalid_spec");
    assert!(commands(&exec).is_empty());
}

#[tokio::test]
async fn create_returns_a_validated_identifier() {
    let (engine, exec) = engine(vec![
        ("create", ok(&format!("{}\n", id()))),
        ("create", ok("--all\n")),
    ]);
    assert_eq!(engine.create(&spec()).await, Ok(id()));
    let created = commands(&exec).remove(0);
    let given = created
        .strip_prefix("create --security-opt=seccomp=")
        .unwrap();
    let file = given.split(' ').next().unwrap();
    assert!(
        file.ends_with(".json") && !Path::new(file).exists(),
        "{file}"
    );
    let error = engine.create(&spec()).await.unwrap_err();
    assert_eq!(error.variant(), "untrusted_output");
}

#[tokio::test]
async fn no_container_is_created_without_a_seccomp_profile() {
    let without = INFO.replace("\"seccompEnabled\": true", "\"seccompEnabled\": false");
    let (engine, exec) = engine_with(without, vec![]);
    let error = engine.create(&spec()).await.unwrap_err();
    assert!(error.to_string().contains("seccomp"), "{error}");
    assert!(commands(&exec).is_empty());
}

#[test]
fn a_symbolic_link_to_the_socket_is_refused() {
    let dir = std::env::temp_dir().join(format!("spillway-engine-link-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let link = dir.join("innocent");
    std::os::unix::fs::symlink("/run", &link).unwrap();
    let engine_dir = dir.join("engine");
    std::fs::create_dir_all(&engine_dir).unwrap();
    let real = std::fs::canonicalize(&dir).unwrap();
    let results = [
        resolve_bind(link.to_str().unwrap(), None),
        resolve_bind(
            engine_dir.to_str().unwrap(),
            Some(&real.join("engine/api.socket")),
        ),
        resolve_bind(dir.to_str().unwrap(), None),
    ];
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(results[0].is_err() && results[1].is_err());
    let found = results[2].as_ref().unwrap();
    assert_eq!(found.path, real.to_str().unwrap());
    assert!(found.relabel, "this account owns it");
}

#[tokio::test]
async fn removals_are_idempotent_and_never_forced_on_shared_objects() {
    let (engine, exec) = engine(vec![
        ("rm --force", ok("")),
        ("rm --force", ok("ws-demo-web\n")),
        (
            "network rm",
            fail("unable to find network: network not found"),
        ),
        (
            "volume rm",
            fail("volume x is being used by 6e0a: volume is being used"),
        ),
    ]);
    let opts = RemoveOpts {
        force: true,
        anonymous_volumes: false,
    };
    assert_eq!(engine.remove(&id(), opts).await, Ok(Removed::NotFound));
    assert_eq!(engine.remove(&id(), opts).await, Ok(Removed::Removed));
    let net = NetworkName::new("n").unwrap();
    assert_eq!(engine.remove_network(&net).await, Ok(Removed::NotFound));
    let error = engine
        .remove_volume(&VolumeName::new("x").unwrap())
        .await
        .unwrap_err();
    assert_eq!(error.variant(), "conflict");
    assert_eq!(commands(&exec)[2..], ["network rm n", "volume rm x"]);
}

#[tokio::test]
async fn waiting() {
    let oom = INSPECT.replace("\"OOMKilled\": false", "\"OOMKilled\": true");
    let (engine, _) = engine(vec![
        ("wait", Err("TIMEOUT".into())),
        ("wait", ok("137\n")),
        ("inspect", ok(&oom)),
        (
            "wait",
            fail("no container with name or ID: no such container"),
        ),
    ]);
    let id = id();
    let wait = || engine.wait(&id, Some(Duration::from_secs(1)));
    assert_eq!(wait().await, Ok(ExitOutcome::TimedOut));
    assert_eq!(wait().await, Ok(ExitOutcome::OomKilled));
    assert_eq!(wait().await.unwrap_err().variant(), "not_found");
}

#[tokio::test]
async fn stats_without_identifier_run_nothing() {
    let (engine, exec) = engine(vec![]);
    assert_eq!(engine.stats(&[]).await, Ok(vec![]));
    assert!(commands(&exec).is_empty());
}

#[tokio::test]
async fn logs_merge_both_streams() {
    let (engine, exec) = engine(vec![
        ("inspect", ok(INSPECT)),
        (
            "logs",
            ok("2026-12-21T21:21:41Z one\n2026-12-21T21:21:43Z three\n"),
        ),
        ("inspect", ok(INSPECT)),
        (
            "logs",
            fail("no container with name or ID: no such container"),
        ),
        ("inspect", ok(INSPECT)),
    ]);
    let mut query = LogQuery::tail(10);
    query.since = Timestamp::from_unix(0);
    let lines = engine.logs(&id(), &query).await.unwrap();
    let texts: Vec<_> = lines.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(texts, ["one", "err", "three"]);
    assert_eq!(lines[0].container.as_str(), "ws-demo-web");
    let error = engine.logs(&id(), &query).await.unwrap_err();
    assert_eq!(error.variant(), "not_found");
    assert_eq!(engine.logs(&id(), &LogQuery::tail(0)).await, Ok(vec![]));
    assert_eq!(commands(&exec).len(), 5);
}

#[tokio::test]
async fn inspect_follows_volumes_that_are_bind_mounts() {
    let bind = include_str!("../../tests/fixtures/volume-inspect-bind.json");
    let (engine, _) = engine(vec![
        ("inspect", ok(INSPECT_PROJECT)),
        ("volume inspect ws-demo_engine", ok(bind)),
        ("inspect", ok(INSPECT_PROJECT)),
        ("volume inspect", fail("no such volume")),
    ]);
    let posture = engine.inspect(&id()).await.unwrap();
    assert!(posture.engine_socket_mounted);
    // A volume that cannot be looked at is not "the container is gone", which would pass.
    let error = engine.inspect(&id()).await.unwrap_err();
    assert_eq!(error.variant(), "untrusted_output");
}

#[tokio::test]
async fn ensure_creates_only_what_is_missing() {
    let list = include_str!("../../tests/fixtures/network-ls.json");
    let (engine, exec) = engine(vec![
        ("network ls", ok(list)),
        ("network ls", ok("[]")),
        (
            "network create",
            fail("network name x already used: network already exists"),
        ),
        ("volume ls", ok("[]")),
        ("volume create", fail("disk full")),
    ]);
    let labels = Labels::new(ObjectKind::Workspace, "dev").unwrap();
    let network = NetworkSpec {
        name: NetworkName::new("ws-demo_app").unwrap(),
        labels: labels.clone(),
        internal: false,
    };
    assert!(engine.ensure_network(&network).await.is_ok());
    assert!(engine.ensure_network(&network).await.is_ok());
    let volume = VolumeSpec {
        name: VolumeName::new("ws-demo_data").unwrap(),
        labels,
    };
    let error = engine.ensure_volume(&volume).await.unwrap_err();
    assert_eq!(error.variant(), "runtime");
    assert_eq!(commands(&exec).len(), 5);
}

#[tokio::test]
async fn pulling() {
    let image = include_str!("../../tests/fixtures/image-inspect.json");
    let (engine, exec) = engine(vec![
        ("image inspect", fail("localhost/app: image not known")),
        ("image inspect", fail("localhost/app: image not known")),
        ("pull", ok("anything\n")),
        ("image inspect", ok(image)),
        ("image inspect", ok(image)),
    ]);
    let app = ImageRef::new("localhost/app").unwrap();
    let error = engine.ensure_image(&app, PullPolicy::Never).await;
    assert_eq!(error.unwrap_err().variant(), "not_found");
    assert!(engine.ensure_image(&app, PullPolicy::Missing).await.is_ok());
    assert_eq!(commands(&exec)[2], "pull --quiet localhost/app");
    // Present: the registry is not asked.
    assert!(engine.ensure_image(&app, PullPolicy::Missing).await.is_ok());
    assert_eq!(commands(&exec).len(), 5);
}

#[tokio::test]
async fn what_watches_a_container_of_a_group_starts_in_a_scope_of_its_own() {
    let id = id();
    let inspect = format!("container inspect --format={{{{.Pod}}}} {id}");
    let scope = format!(
        "systemd-run --user --scope --quiet --collect \
         --description=Spillway: watches container {id} -- /usr/bin/podman start {id}"
    );
    let (subject, exec) = engine(vec![
        ("container inspect", ok("5e1f\n")),
        ("systemd-run", ok(id.as_str())),
    ]);
    subject.start(&id).await.unwrap();
    assert_eq!(commands(&exec), [inspect.clone(), scope]);

    // Alone, it has one from the engine.
    let (subject, exec) = engine(vec![("container inspect", ok("\n")), ("start", ok(""))]);
    subject.start(&id).await.unwrap();
    assert_eq!(commands(&exec), [inspect, format!("start {id}")]);

    // No systemd, no scope.
    let info = INFO.replace(
        "\"cgroupManager\": \"systemd\"",
        "\"cgroupManager\": \"cgroupfs\"",
    );
    assert_ne!(info, INFO);
    let (subject, exec) = engine_with(info, vec![("start", ok(""))]);
    subject.start(&id).await.unwrap();
    assert_eq!(commands(&exec), [format!("start {id}")]);

    let (subject, _) = engine(vec![
        ("container inspect", ok("5e1f\n")),
        ("systemd-run", fail("no such container")),
    ]);
    let error = subject.start(&id).await.unwrap_err();
    assert!(matches!(error, EngineError::NotFound(_)), "{error:?}");

    let bus =
        "Failed to connect to user scope bus via local transport: No such file or directory\n";
    let (subject, _) = engine(vec![
        ("container inspect", ok("5e1f\n")),
        ("systemd-run", Err(bus.into())),
    ]);
    let error = subject.start(&id).await.unwrap_err();
    assert!(matches!(error, EngineError::Unavailable(_)), "{error:?}");
    let message = error.to_string();
    assert!(message.contains("enable-linger"), "{message}");
    println!("{message}");
}
