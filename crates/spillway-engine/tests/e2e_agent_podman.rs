//! An agent container (`spillway_engine::agent`) on real, rootless Podman.
//!
//! Ignored by default. To run it:
//!
//! ```text
//! SPILLWAY_E2E_ENGINE=podman cargo test -p spillway-engine --all-features \
//!     --test e2e_agent_podman -- --ignored --nocapture
//! ```
//!
//! Like `e2e_podman`, it refuses to run where containers are running unless
//! `SPILLWAY_E2E_SHARED=1` accepts it, names everything after a random identifier, and uses an
//! image already present (`SPILLWAY_E2E_IMAGE`, default `docker.io/library/alpine:3.22`), which it
//! pins by the digest it has here. The gateway is a stand-in that answers on its port: the real one is
//! tested with `spillway-env`.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use spillway_engine::agent::{self, Agent, Input, Purpose};
use spillway_engine::gateway::Gateway;
use spillway_engine::podman::{PodmanConfig, PodmanEngine};
use spillway_engine::posture::MountRules;
use spillway_engine::workspace::{self, Scope};
use spillway_engine::{
    ContainerEngine, ExitOutcome, ImageRef, LogQuery, NetworkName, ResourceLimits, WorkspaceNames,
};

const PODMAN: &str = "/usr/bin/podman";

fn run(program: &str, dir: &Path, args: &[&str]) -> Output {
    Command::new(program)
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

#[track_caller]
fn git(dir: &Path, args: &[&str]) {
    let identity = [
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@example.com",
        "-c",
        "commit.gpgsign=false",
    ];
    let out = run("/usr/bin/git", dir, &[&identity[..], args].concat());
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn podman(args: &[&str]) -> Output {
    run(PODMAN, Path::new("/"), args)
}

/// Removes the container and the network of this test, whether it passed or not.
struct Cleanup(String);

impl Drop for Cleanup {
    fn drop(&mut self) {
        let gateway = format!("{}_gateway", self.0);
        for name in [&self.0, &gateway] {
            podman(&["rm", "--force", "--time", "0", "--volumes", name]);
        }
        for name in [&self.0, &gateway] {
            podman(&["network", "rm", name]);
        }
    }
}

/// `image` with the digest the engine knows it by.
fn pinned(image: &str) -> ImageRef {
    let out = podman(&[
        "image",
        "inspect",
        "--format",
        "{{index .RepoDigests 0}}",
        image,
    ]);
    assert!(out.status.success(), "{image} is not on this machine");
    ImageRef::new(String::from_utf8(out.stdout).unwrap().trim()).unwrap()
}

#[tokio::test]
#[ignore = "needs rootless Podman: set SPILLWAY_E2E_ENGINE=podman"]
async fn an_agent_sees_its_worktree_only_on_real_podman() {
    assert_eq!(
        std::env::var("SPILLWAY_E2E_ENGINE").as_deref(),
        Ok("podman"),
        "set SPILLWAY_E2E_ENGINE=podman to run the end-to-end tests"
    );
    let running = podman(&["ps", "--quiet"]);
    assert!(running.status.success(), "podman ps");
    assert!(
        running.stdout.is_empty() || std::env::var("SPILLWAY_E2E_SHARED").as_deref() == Ok("1"),
        "containers are running here: use a throwaway environment, or set SPILLWAY_E2E_SHARED=1"
    );
    let image = std::env::var("SPILLWAY_E2E_IMAGE")
        .unwrap_or_else(|_| "docker.io/library/alpine:3.22".into());
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let slug = format!("e2eg{:x}", nanos & 0xffff_ffff_ffff);
    let names = WorkspaceNames::new(slug.as_str()).unwrap();

    // A linked worktree of a clone of a local bare repository.
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    git(
        &root,
        &["init", "--quiet", "--bare", "-b", "main", "origin"],
    );
    git(&root, &["clone", "--quiet", "origin", "clone"]);
    let clone = root.join("clone");
    git(&clone, &["commit", "--quiet", "--allow-empty", "-m", "c"]);
    git(
        &clone,
        &["worktree", "add", "--quiet", "-b", "feat", "../tree"],
    );
    let worktree = root.join("tree");
    let git_file = fs::read(worktree.join(".git")).unwrap();

    let script = format!(
        "echo uid $(id -u); grep -E '^(CapEff|NoNewPrivs):' /proc/self/status
         pwd; echo home $HOME; echo given $GIVEN; touch $HOME/x /tmp/x && echo home-writable
         echo from-agent > /workspace/result && echo worktree-writable
         echo redirected > /workspace/.git || echo git-file-read-only
         ls {} 2>/dev/null || echo clone-not-visible
         touch /etc/x 2>/dev/null || echo rootfs-read-only
         touch /opt/agent/x 2>/dev/null || echo program-read-only
         cat /opt/agent/tool
         ip route | grep -q ^default || echo no-default-route
         nc -w 3 1.1.1.1 443 </dev/null 2>/dev/null || echo no-direct-way-out
         nslookup example.com >/dev/null 2>&1 || echo no-outside-names
         for i in 1 2 3; do nc -w 5 gateway 3128 </dev/null && break; sleep 1; done
         echo proxy $HTTPS_PROXY
         echo done",
        clone.display()
    );
    let program = root.join("agent-program");
    fs::create_dir(&program).unwrap();
    fs::write(program.join("tool"), "the-program\n").unwrap();
    // In place of `spillway-env egress`.
    let stand_in = root.join("gateway");
    fs::write(
        &stand_in,
        "#!/bin/sh\necho gateway: ready\nexec nc -lk -p 3128 -e /bin/echo from-the-$1\n",
    )
    .unwrap();
    fs::set_permissions(&stand_in, fs::Permissions::from_mode(0o755)).unwrap();
    let rules = root.join("egress.toml");
    fs::write(&rules, "").unwrap();
    let image = pinned(&image);
    let plan = agent::plan(Agent {
        purpose: Purpose::Agent,
        workspace: &names,
        environment: "e2e",
        project: "demo",
        worktree: &worktree,
        image: image.clone(),
        argv: ["sh", "-c", &script].map(str::to_string).to_vec(),
        env: BTreeMap::from([("GIVEN".to_string(), "yes".to_string())]),
        inputs: &[Input {
            source: &program,
            target: "/opt/agent",
        }],
        home: None,
        resources: ResourceLimits::new(0.5, 128 << 20, 64).unwrap(),
        gateway: Gateway {
            image,
            program: &stand_in,
            rules: &rules,
        },
    })
    .unwrap();

    let engine = PodmanEngine::new(PodmanConfig::new(NetworkName::new("edge").unwrap())).unwrap();
    let cleanup = Cleanup(Purpose::Agent.name(&names));
    let id = agent::start(&engine, Purpose::Agent, &names, &plan)
        .await
        .unwrap();
    let outcome = engine
        .wait(&id, Some(Duration::from_secs(120)))
        .await
        .unwrap();
    assert_eq!(outcome, ExitOutcome::Exited(0));
    let lines = engine.logs(&id, &LogQuery::tail(100)).await.unwrap();
    let said: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
    for expected in [
        "uid 0",
        "CapEff:\t0000000000000000",
        "NoNewPrivs:\t1",
        "/workspace",
        "home /home/agent",
        "given yes",
        "home-writable",
        "worktree-writable",
        "git-file-read-only",
        "clone-not-visible",
        "rootfs-read-only",
        "program-read-only",
        "the-program",
        "no-default-route",
        "no-direct-way-out",
        "no-outside-names",
        "from-the-egress",
        "proxy http://gateway:3128",
        "done",
    ] {
        // Control characters such as a tab are cleaned out of the lines.
        let expected = spillway_engine::clean_text(expected, 100);
        assert!(said.contains(&expected.as_str()), "{expected:?}: {said:?}");
    }
    assert_eq!(fs::read(worktree.join(".git")).unwrap(), git_file);
    assert_eq!(
        fs::read_to_string(worktree.join("result")).unwrap(),
        "from-agent\n"
    );

    // It is audited and removed as part of its workspace.
    let scope = Scope::new(names, &[], NetworkName::new("edge").unwrap()).unwrap();
    let limits = ResourceLimits::new(1.0, 512 << 20, 256).unwrap();
    let mut mounts = MountRules::default();
    mounts.allow(&worktree);
    let report = workspace::audit(&engine, &scope, &limits, Duration::from_secs(5), &mounts)
        .await
        .unwrap();
    assert!(!report.violated(), "{:?}", report.error_message());
    assert_eq!(report.warnings(), Vec::<String>::new());
    let report = workspace::cleanup(&engine, &scope).await.unwrap();
    assert!(report.is_complete(), "{:?}", report.failures);
    let removed: Vec<&str> = report.removed.iter().map(|o| o.name.as_str()).collect();
    let gateway = format!("{}_gateway", cleanup.0);
    let expected = [cleanup.0.as_str(), gateway.as_str()];
    assert_eq!(removed, [expected, expected].concat());
}
