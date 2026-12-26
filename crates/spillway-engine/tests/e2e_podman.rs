//! The conformance suite on real, rootless Podman.
//!
//! Ignored by default. To run it, on a throwaway environment:
//!
//! ```text
//! SPILLWAY_E2E_ENGINE=podman cargo test -p spillway-engine --all-features \
//!     --test e2e_podman -- --ignored --nocapture
//! ```
//!
//! It refuses to run where other containers exist, unless `SPILLWAY_E2E_SHARED=1` accepts it:
//! it only touches objects named after its own random identifier. The image
//! (`SPILLWAY_E2E_IMAGE`, default `docker.io/library/alpine:3.22`) must already be present.

use std::process::Command;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use spillway_engine::podman::{PodmanConfig, PodmanEngine};
use spillway_engine::testing::conformance::{self, Case, Program, Subject, LABEL_TEST};
use spillway_engine::{ContainerEngine, EngineError, ImageRef, NetworkName};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

/// Direct calls, to act as a project command and to check the suite from the outside.
fn podman(args: &[&str]) -> Result<String, EngineError> {
    let out = Command::new("/usr/bin/podman")
        .args(args)
        .output()
        .map_err(|e| EngineError::Unavailable(e.to_string()))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(EngineError::Runtime {
            message: String::from_utf8_lossy(&out.stderr).into_owned(),
        })
    }
}

const LISTS: [(&[&str], &[&str]); 3] = [
    (
        &["ps", "--all", "--format", "{{.Names}}"],
        &["rm", "--force", "--time", "0", "--volumes"],
    ),
    (
        &["volume", "ls", "--format", "{{.Name}}"],
        &["volume", "rm"],
    ),
    (
        &["network", "ls", "--format", "{{.Name}}"],
        &["network", "rm"],
    ),
];

struct Podman {
    engine: PodmanEngine,
    image: String,
    run_id: String,
    shared: String,
}

impl Podman {
    fn leftovers(&self) -> Result<Vec<String>, EngineError> {
        let mut left = Vec::new();
        for (list, _) in LISTS {
            let names = podman(list)?;
            let ours = names.lines().filter(|n| n.contains(&self.run_id));
            left.extend(ours.map(str::to_string));
        }
        Ok(left)
    }
}

#[async_trait]
impl Subject for Podman {
    fn engine(&self) -> &dyn ContainerEngine {
        &self.engine
    }

    fn image(&self) -> ImageRef {
        ImageRef::new(self.image.as_str()).unwrap()
    }

    fn argv(&self, program: &Program) -> Vec<String> {
        let (script, args) = match program {
            Program::RunForever => ("exec sleep 600", vec![]),
            Program::Exit(code) => ("exit \"$1\"", vec![code.to_string()]),
            Program::Print(lines) => ("printf '%s\\n' \"$@\"", lines.clone()),
            Program::PrintEnv => ("env", vec![]),
            Program::PrintLimits => (
                "cd /sys/fs/cgroup && echo cpu $(cat cpu.max) && echo memory $(cat memory.max) \
                 && echo swap $(cat memory.swap.max) && echo pids $(cat pids.max)",
                vec![],
            ),
            Program::PrintPrivileges => {
                ("grep -E '^(CapEff|NoNewPrivs):' /proc/self/status", vec![])
            }
            Program::PrintUidMap => ("cat /proc/self/uid_map", vec![]),
            Program::Exhaust => ("head -c 200m /dev/zero | tail", vec![]),
            Program::Write(path) => ("touch \"$1\"", vec![path.clone()]),
            Program::Resolve(name) => ("getent hosts \"$1\"", vec![name.clone()]),
        };
        let shell = ["sh", "-c", script, "sh"].map(str::to_string);
        [shell.to_vec(), args].concat()
    }

    fn run_id(&self) -> &str {
        &self.run_id
    }

    fn shared_dir(&self) -> String {
        self.shared.clone()
    }

    async fn start_project_container(&self, name: &str) -> Result<(), EngineError> {
        let label = format!("{LABEL_TEST}={}", self.run_id);
        podman(&[
            "run",
            "--detach",
            "--pull=never",
            "--network=none",
            "--name",
            name,
            "--label",
            &label,
            &self.image,
            "sleep",
            "600",
        ])
        .map(|_| ())
    }

    async fn start_restarting_container(&self, name: &str) -> Result<(), EngineError> {
        let label = format!("{LABEL_TEST}={}", self.run_id);
        podman(&[
            "run",
            "--detach",
            "--pull=never",
            "--network=none",
            "--restart=always",
            "--cap-drop=all",
            "--security-opt=no-new-privileges",
            "--read-only",
            "--cpus=0.5",
            "--memory=64m",
            "--memory-swap=64m",
            "--pids-limit=64",
            "--name",
            name,
            "--label",
            &label,
            &self.image,
            "sleep",
            "600",
        ])
        .map(|_| ())
    }

    async fn create_project_storage(&self, volume: &str, network: &str) -> Result<(), EngineError> {
        let label = format!("{LABEL_TEST}={}", self.run_id);
        podman(&["volume", "create", "--label", &label, volume])?;
        podman(&[
            "network",
            "create",
            "--internal",
            "--label",
            &label,
            network,
        ])?;
        Ok(())
    }

    async fn sweep(&self) -> Result<(), EngineError> {
        for (list, remove) in LISTS {
            let names = podman(list)?;
            for name in names.lines().filter(|n| n.contains(&self.run_id)) {
                podman(&[remove, &[name]].concat())?;
            }
        }
        Ok(())
    }
}

#[tokio::test]
#[ignore = "needs rootless Podman: set SPILLWAY_E2E_ENGINE=podman"]
async fn podman_conforms() {
    assert_eq!(
        std::env::var("SPILLWAY_E2E_ENGINE").as_deref(),
        Ok("podman"),
        "set SPILLWAY_E2E_ENGINE=podman to run the end-to-end tests"
    );
    let others = podman(&["ps", "--quiet"]).expect("podman ps");
    assert!(
        others.trim().is_empty() || std::env::var("SPILLWAY_E2E_SHARED").as_deref() == Ok("1"),
        "containers are running here: use a throwaway environment, or set SPILLWAY_E2E_SHARED=1"
    );

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let run_id = format!("e2e{:x}", nanos & 0xffff_ffff_ffff);
    let shared = std::env::temp_dir().join(format!("spillway-{run_id}"));
    std::fs::create_dir_all(&shared).unwrap();
    let mut config = PodmanConfig::new(NetworkName::new("edge").unwrap());
    config.pull_timeout = config.call_timeout;
    let subject = Podman {
        engine: PodmanEngine::new(config).unwrap(),
        image: std::env::var("SPILLWAY_E2E_IMAGE")
            .unwrap_or_else(|_| "docker.io/library/alpine:3.22".into()),
        run_id,
        shared: shared.to_str().unwrap().into(),
    };

    // The cases share nothing: a few at a time.
    let subject = Arc::new(subject);
    let slots = Arc::new(Semaphore::new(4));
    let mut running = JoinSet::new();
    for case in Case::ALL {
        let (subject, slots) = (Arc::clone(&subject), Arc::clone(&slots));
        running.spawn(async move {
            let _slot = slots.acquire().await;
            let started = Instant::now();
            let outcome = conformance::run_case(&*subject, *case).await;
            (case.name(), started.elapsed().as_secs_f32(), outcome)
        });
    }
    let mut failures = Vec::new();
    while let Some(done) = running.join_next().await {
        // A panic is a failure like another: the sweep below must still run.
        match done {
            Ok((name, secs, Ok(()))) => println!("{name:<12} {secs:>5.1}s  ok"),
            Ok((name, secs, Err(why))) => {
                println!("{name:<12} {secs:>5.1}s  FAILED");
                failures.push(format!("{name}: {why}"));
            }
            Err(panic) => failures.push(format!("panic: {panic}")),
        }
    }
    let swept = subject.sweep().await;
    std::fs::remove_dir_all(&shared).unwrap();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    swept.unwrap();
    assert_eq!(subject.leftovers().unwrap(), Vec::<String>::new());
}
