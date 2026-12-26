//! The conformance suite on `FakeEngine`: runs in CI, needs no engine.

use async_trait::async_trait;
use spillway_engine::testing::conformance::{self, Program, Subject};
use spillway_engine::testing::{FakeContainer, FakeEngine, FakeProgram};
use spillway_engine::{
    ContainerEngine, ContainerPosture, EngineError, ImageRef, NetworkName, ObservedLimits,
};

struct Fake(FakeEngine);

impl Fake {
    fn new() -> Self {
        let engine = FakeEngine::new(NetworkName::new("edge").unwrap());
        engine.add_image(&ImageRef::new("localhost/test").unwrap());
        Self(engine)
    }
}

#[async_trait]
impl Subject for Fake {
    fn engine(&self) -> &dyn ContainerEngine {
        &self.0
    }

    fn image(&self) -> ImageRef {
        ImageRef::new("localhost/test").unwrap()
    }

    fn argv(&self, program: &Program) -> Vec<String> {
        match program.clone() {
            Program::RunForever => FakeProgram::RunForever,
            Program::Exit(code) => FakeProgram::Exit(code),
            Program::Print(lines) => FakeProgram::Print(lines),
            Program::PrintEnv => FakeProgram::PrintEnv,
            Program::PrintLimits => FakeProgram::PrintLimits,
            Program::PrintPrivileges => FakeProgram::PrintPrivileges,
            Program::PrintUidMap => FakeProgram::PrintUidMap,
            Program::Exhaust => FakeProgram::Exhaust,
            Program::Write(path) => FakeProgram::Write(path),
            Program::Resolve(name) => FakeProgram::Resolve(name),
        }
        .argv()
    }

    fn run_id(&self) -> &str {
        "fake"
    }

    fn shared_dir(&self) -> String {
        "/srv/shared".into()
    }

    async fn start_project_container(&self, name: &str) -> Result<(), EngineError> {
        let container = FakeContainer::running(name, ContainerPosture::default());
        self.0.add_container(container).map(|_| ())
    }

    async fn start_restarting_container(&self, name: &str) -> Result<(), EngineError> {
        let posture = ContainerPosture {
            restarts: true,
            no_new_privileges: true,
            read_only_rootfs: true,
            limits: ObservedLimits {
                cpus: Some(0.5),
                memory_bytes: Some(64 << 20),
                pids: Some(64),
            },
            ..Default::default()
        };
        let container = FakeContainer::running(name, posture);
        self.0.add_container(container).map(|_| ())
    }

    async fn create_project_storage(&self, volume: &str, network: &str) -> Result<(), EngineError> {
        self.0.add_volume(volume, &[])?;
        self.0.add_network(network, &[])
    }

    async fn sweep(&self) -> Result<(), EngineError> {
        Ok(())
    }
}

#[tokio::test]
async fn fake_engine_conforms() {
    let failures = conformance::run(&Fake::new()).await;
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The suite is not a rubber stamp: an engine that is not rootless fails it.
#[tokio::test]
async fn a_rootful_engine_does_not_conform() {
    let fake = Fake::new();
    fake.0.set_capabilities(|c| c.rootless = false);
    let failures = conformance::run(&fake).await;
    assert!(failures.iter().any(|f| f.starts_with("discovery")));
    assert!(failures
        .iter()
        .any(|f| f.contains("does not support rootless")));
}
