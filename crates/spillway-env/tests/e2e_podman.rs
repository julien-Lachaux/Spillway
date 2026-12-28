//! `workspace.*` through the built binary on real, rootless Podman.
//!
//! Ignored by default. To run it:
//!
//! ```text
//! SPILLWAY_E2E_ENGINE=podman cargo test -p spillway-env --test e2e_podman -- --ignored --nocapture
//! ```
//!
//! It refuses to run where containers are running, unless `SPILLWAY_E2E_SHARED=1` accepts it.
//! Every object it makes is named after a random prefix and removed at the end; the engine
//! wrapper given to Spillway refuses to change anything else. Spillway's own settings, state,
//! routes and repositories are in a temporary folder, the proxy is not contacted, and the edge
//! network is a throwaway one. The image (`SPILLWAY_E2E_IMAGE`, default
//! `docker.io/library/alpine:3.22`) must already be present: nothing is pulled. The test of an
//! isolated agent also needs the image of the gateway, which it names when it is not there.
//!
//! `SPILLWAY_E2E_DIR`: where the temporary folder is made, to try the SELinux labels of a home
//! folder. `SPILLWAY_E2E_NO_LIMITS=1`: the kernel enforces no limit, so do not look for their
//! effect. `SPILLWAY_E2E_ONLINE=1`: also reach an allowed domain name of the Internet.
#![cfg(all(unix, debug_assertions))]

use std::fs;
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_spillway-env");
const UID: &str = "SPILLWAY_TEST_UID";
const PODMAN: &str = "/usr/bin/podman";

fn podman_output(args: &[&str]) -> Output {
    Command::new(PODMAN).args(args).output().expect("podman")
}

/// Direct calls, to check from the outside.
#[track_caller]
fn podman(args: &[&str]) -> String {
    let out = podman_output(args);
    assert!(
        out.status.success(),
        "podman {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn image() -> String {
    std::env::var("SPILLWAY_E2E_IMAGE").unwrap_or_else(|_| "docker.io/library/alpine:3.22".into())
}

/// [`image`], as an isolated project names it.
fn digest() -> String {
    let digest = "{{index .RepoDigests 0}}";
    podman(&["image", "inspect", "--format", digest, &image()])
}

/// A throwaway machine whose project is named after a unique prefix.
struct Machine {
    dir: TempDir,
    project: String,
}

impl Machine {
    fn new(tag: &str) -> Self {
        assert_eq!(
            std::env::var("SPILLWAY_E2E_ENGINE").as_deref(),
            Ok("podman"),
            "set SPILLWAY_E2E_ENGINE=podman to run the end-to-end tests"
        );
        assert!(
            podman(&["ps", "--quiet"]).is_empty()
                || std::env::var("SPILLWAY_E2E_SHARED").as_deref() == Ok("1"),
            "containers are running here: use a throwaway environment, or set SPILLWAY_E2E_SHARED=1"
        );
        podman(&["image", "exists", &image()]);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let m = Self {
            dir: match std::env::var_os("SPILLWAY_E2E_DIR") {
                Some(dir) => tempfile::tempdir_in(dir).unwrap(),
                None => tempfile::tempdir().unwrap(),
            },
            project: format!("e2e{tag}{:x}", nanos & 0xffff_ffff_ffff),
        };
        for folder in ["root", "home", "programs"] {
            fs::create_dir_all(m.path(folder)).unwrap();
        }
        m.write(
            "root/etc/spillway/environment.conf",
            &format!(
                "SPILLWAY_ENV_NAME=e2e\nSPILLWAY_DEV_DOMAIN=dev.example.com\n\
                 SPILLWAY_OPERATOR=Jane Doe\nSPILLWAY_EDGE_NETWORK={}\n",
                m.edge()
            ),
        );
        m.write("root/etc/spillway/layout-version", "6\n");
        let folder = m.path("root/var/lib/spillway/operator");
        fs::create_dir_all(&folder).unwrap();
        for folder in [&folder, folder.parent().unwrap()] {
            fs::set_permissions(folder, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let uid = fs::metadata(&folder).unwrap().uid();
        m.write(
            "root/etc/passwd",
            &format!("spillway-operator:x:{uid}:{uid}::/home/o:/bin/sh\n"),
        );
        m.engine_guard();
        m.script("programs/git", "exec /usr/bin/git \"$@\"");
        m.script("programs/systemd-run", "exec /usr/bin/systemd-run \"$@\"");
        m.script("programs/claude-trust", "exit 0");
        // The proxy is not contacted.
        m.script("programs/curl", "printf 200");
        m
    }

    fn edge(&self) -> String {
        format!("{}-edge", self.project)
    }

    /// Whether an object of the engine is one of this test's.
    fn ours(&self, name: &str) -> bool {
        name == self.edge()
            || ["ws", "agent", "tests"]
                .iter()
                .any(|kind| name.starts_with(&format!("{kind}-{}-", self.project)))
    }

    /// Stands for Podman: gives it back the account's own folders, and refuses to change an
    /// object that is not this test's.
    fn engine_guard(&self) {
        let mut restore = String::new();
        for name in ["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME"] {
            match std::env::var(name) {
                Ok(value) => restore.push_str(&format!("export {name}='{value}'\n")),
                Err(_) => restore.push_str(&format!("unset {name}\n")),
            }
        }
        let (project, edge) = (&self.project, self.edge());
        let refused = self.text("refused");
        self.script(
            "programs/engine",
            &format!(
                r#"{restore}
refuse() {{ echo "$*" >> '{refused}'; echo "Error: e2e guard" >&2; exit 125; }}
ours() {{ case "$1" in ws-{project}-*|agent-{project}-*|tests-{project}-*|{edge}) ;; *) return 1 ;; esac; }}
for last; do :; done
case "$1 $2" in
  "rm "*|"stop "*|"start "*|"kill "*)
    # A container already gone has no name: the engine answers for itself.
    name=$({PODMAN} container inspect --format '{{{{.Name}}}}' "$last" 2>/dev/null)
    [ -z "$name" ] || ours "$name" || refuse "$*" ;;
  "volume rm"|"network rm"|"pod create"|"pod rm") ours "$last" || refuse "$*" ;;
  "pull "*|"pod "*|"system "*|"rmi "*|"image rm"|"volume prune"|"network prune") refuse "$*" ;;
esac
exec {PODMAN} "$@""#
            ),
        );
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
    }

    fn text(&self, relative: &str) -> String {
        self.path(relative).display().to_string()
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.path(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn script(&self, relative: &str, body: &str) {
        self.write(relative, &format!("#!/bin/sh\n{body}\n"));
        fs::set_permissions(self.path(relative), fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn git(&self, dir: &str, args: &[&str]) -> String {
        let output = Command::new("/usr/bin/git")
            .args(args)
            .current_dir(dir)
            .env_clear()
            .env("HOME", self.path("home"))
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }

    fn repo(&self) -> String {
        self.text(&format!("home/spillway/{}/repo", self.project))
    }

    /// A clone of a local bare repository, whose `up` command is `up` and is approved.
    /// `$ENGINE`, `$IMAGE` and `$RUN` are set for it.
    fn project(&self, up: &str) {
        let (bare, repo) = (self.text("origin.git"), self.repo());
        fs::create_dir_all(&bare).unwrap();
        self.git(&bare, &["init", "--quiet", "--bare", "-b", "main"]);
        fs::create_dir_all(&repo).unwrap();
        self.git(&repo, &["clone", "--quiet", &bare, "."]);
        let definition = format!(
            "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"{}\"\n\
             [workspace]\nup = [\".spillway/up\"]\ndown = [\".spillway/down\"]\n\
             timeout_seconds = 120\n",
            self.project
        );
        let base = format!("home/spillway/{}/repo/.spillway", self.project);
        self.write(&format!("{base}/project.toml"), &definition);
        // PID 1 ignores a signal it does not handle: without the trap, a stop waits.
        let preamble = format!(
            "set -eu\nENGINE='{}'\nIMAGE='{}'\nN=$SPILLWAY_WORKSPACE_NAME\n\
             RUN=\"$ENGINE run --detach --pull=never\"\n\
             IDLE='trap \"exit 0\" TERM; sleep 600 & wait'\n",
            self.text("programs/engine"),
            image()
        );
        self.script(&format!("{base}/up"), &format!("{preamble}{up}"));
        self.script(&format!("{base}/down"), "echo stopping");
        self.git(&repo, &["add", "--all"]);
        self.git(&repo, &["commit", "--quiet", "-m", "c"]);
        self.git(&repo, &["push", "--quiet", "-u", "origin", "main"]);
        self.git(&repo, &["remote", "set-head", "origin", "main"]);
        let review = ["project", "review", &self.project, "--contents", "--json"];
        let copy = self.cli(&review);
        data(&copy);
        self.write("copy.json", &String::from_utf8(copy.stdout).unwrap());
        let copy = self.text("copy.json");
        let mut args = vec!["project", "approve", "--from", &copy, "--json"];
        // The account of the tests owns the files, so it stands for the operator.
        let operator = |args: &[&str]| self.command(args).env_remove(UID).output().unwrap();
        let shown = data(&operator(&args));
        args.extend(["--fingerprint", shown["fingerprint"].as_str().unwrap()]);
        data(&operator(&args));
    }

    /// Make the project an isolated one: `sections` follow its name in the definition, which is
    /// committed with whatever else is in the clone.
    fn isolated(&self, sections: &str) {
        let repo = self.repo();
        let definition = format!(
            "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"{}\"\n{sections}",
            self.project
        );
        fs::write(format!("{repo}/.spillway/project.toml"), definition).unwrap();
        self.git(&repo, &["config", "user.name", "env"]);
        self.git(&repo, &["config", "user.email", "env@example.com"]);
        self.git(&repo, &["add", "--all"]);
        self.git(&repo, &["commit", "--quiet", "-m", "isolated"]);
        self.git(&repo, &["push", "--quiet"]);
    }

    /// The provider `demo`, whose program in a container is `script`; only `example.com` may be
    /// reached.
    fn provider(&self, script: &str) {
        self.write("program/agent", script);
        fs::set_permissions(
            self.path("program/agent"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        self.write("key", "a-key\n");
        self.write(
            "root/etc/spillway/providers.toml",
            &format!(
                "[providers.demo]\ncommand = [\"none\"]\n[providers.demo.container]\n\
                 program = \"{}\"\ncommand = [\"/agent\", \"{{model}}\", \"{{role}}\", \
                 \"{{instructions}}\"]\n\
                 key = \"DEMO_KEY\"\nkey_file = \"{}\"\n",
                self.text("program/agent"),
                self.text("key")
            ),
        );
        self.write(
            "root/etc/spillway/egress.toml",
            "domains = [\"example.com\"]\n",
        );
    }

    /// One session of the provider `demo`, to its end: what `agent.show` says then, and its log.
    #[track_caller]
    fn session(&self, slug: &str, brief: &str, timeout_seconds: u64) -> (Value, Vec<String>) {
        let started = Instant::now();
        data(&self.rpc(
            "agent.start",
            json!({"slug": slug, "role": "dev-back", "provider": "demo", "model": "model-a",
                   "brief": brief, "attempt": 1, "timeout_seconds": timeout_seconds}),
        ));
        let asked = json!({ "slug": slug });
        let done = loop {
            let shown = data(&self.rpc("agent.show", asked.clone()));
            if shown["state"] == "exited" {
                break shown;
            }
            assert!(started.elapsed() < Duration::from_secs(90), "{shown}");
            std::thread::sleep(Duration::from_millis(200));
        };
        println!("agent: {:.1}s", started.elapsed().as_secs_f32());
        let logs = data(&self.rpc("agent.logs", asked));
        let lines: Vec<String> = logs["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l.as_str().unwrap().to_string())
            .collect();
        println!("{}", lines.join("\n"));
        (done, lines)
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(BIN);
        command
            .args(args)
            .env_clear()
            .env("HOME", self.path("home"))
            .env("SPILLWAY_TEST_ROOT", self.path("root"))
            .env("SPILLWAY_TEST_PROGRAMS", self.path("programs"))
            .env("SPILLWAY_TEST_WAIT_SECONDS", "0")
            // The agents' account, for the program: another one than the operator's.
            .env(UID, "54321")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for name in [
            "USER",
            "LOGNAME",
            "XDG_RUNTIME_DIR",
            "DBUS_SESSION_BUS_ADDRESS",
        ] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        command
    }

    fn cli(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    fn rpc(&self, command: &str, args: Value) -> Output {
        let request =
            json!({"contract": 1, "command": command, "actor": "orchestrator", "args": args});
        let mut child = self
            .command(&["rpc"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(request.to_string().as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    fn up(&self, branch: &str) -> Output {
        self.rpc(
            "workspace.up",
            json!({"repo": self.project, "branch": branch}),
        )
    }

    fn slug(&self, branch: &str) -> String {
        format!("{}-{branch}", self.project)
    }

    /// Names of this test's objects in one listing of the engine, sorted.
    fn listed(&self, list: &[&str]) -> Vec<String> {
        let mut names: Vec<String> = podman(list)
            .lines()
            .filter(|n| self.ours(n))
            .map(str::to_string)
            .collect();
        names.sort();
        names
    }

    fn containers(&self) -> Vec<String> {
        self.listed(&["ps", "--all", "--format", "{{.Names}}"])
    }

    fn volumes(&self) -> Vec<String> {
        self.listed(&["volume", "ls", "--format", "{{.Name}}"])
    }

    fn pods(&self) -> Vec<String> {
        self.listed(&["pod", "ls", "--format", "{{.Name}}"])
    }

    fn networks(&self) -> Vec<String> {
        self.listed(&["network", "ls", "--format", "{{.Name}}"])
    }

    fn state(&self, container: &str) -> String {
        podman(&[
            "container",
            "inspect",
            "--format",
            "{{.State.Status}}",
            container,
        ])
    }

    /// What the guard refused: always nothing.
    #[track_caller]
    fn nothing_refused(&self) {
        let refused = fs::read_to_string(self.path("refused")).unwrap_or_default();
        assert_eq!(refused, "", "Spillway tried to change something else");
    }
}

/// Removes this test's objects, whether it passed or not.
impl Drop for Machine {
    fn drop(&mut self) {
        // A container that others depend on goes after them.
        for _ in 0..4 {
            for name in self.containers() {
                podman_output(&["rm", "--force", "--time", "0", "--volumes", &name]);
            }
        }
        for name in self.volumes() {
            podman_output(&["volume", "rm", &name]);
        }
        for name in self.networks() {
            podman_output(&["network", "rm", &name]);
        }
        for name in self.pods() {
            podman_output(&["pod", "rm", "--force", "--time", "0", &name]);
        }
        let left = [
            self.containers(),
            self.volumes(),
            self.networks(),
            self.pods(),
        ]
        .concat();
        if !left.is_empty() {
            eprintln!("left behind, to remove by hand: {}", left.join(" "));
        }
    }
}

fn lines(o: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|_| panic!("not JSON: {l}")))
        .collect()
}

#[track_caller]
fn data(o: &Output) -> Value {
    let all = lines(o);
    let last = all.last().expect("a result line");
    assert_eq!(
        (o.status.code(), &last["ok"]),
        (Some(0), &json!(true)),
        "{all:#?} {}",
        String::from_utf8_lossy(&o.stderr)
    );
    last["data"].clone()
}

#[track_caller]
fn failure(o: &Output, code: &str) -> Value {
    let all = lines(o);
    let last = all.last().expect("a result line");
    assert_eq!(last["error"]["code"], code, "{all:#?}");
    assert_ne!(o.status.code(), Some(0));
    last["error"].clone()
}

/// An application as a well-behaved project starts one: every limit, the allowed capabilities,
/// a named and an anonymous volume, its own network, the edge network, a dependency between
/// containers, one that shares another's network, and a task that ended.
const APPLICATION: &str = r#"
LIMITS="--cpus $SPILLWAY_CONTAINER_CPUS --memory $SPILLWAY_CONTAINER_MEMORY
  --memory-swap $SPILLWAY_CONTAINER_MEMORY --pids-limit $SPILLWAY_CONTAINER_PIDS"
HARDENED="$LIMITS --cap-drop=all --security-opt=no-new-privileges"
CAPS=
for cap in $SPILLWAY_CONTAINER_CAPABILITIES; do CAPS="$CAPS --cap-add $cap"; done
$ENGINE container exists $N-db && exit 0
$ENGINE network create --internal ${N}_data
$ENGINE volume create ${N}_pgdata
$RUN --name $N-db $HARDENED $CAPS --network ${N}_data -v ${N}_pgdata:/data $IMAGE sh -c "$IDLE"
$RUN --name $N-web $HARDENED --read-only --requires $N-db -v /cache \
  --network ${N}_data --network $SPILLWAY_EDGE_NETWORK:alias=$N-web $IMAGE \
  sh -c "echo listening; echo warming >&2; $IDLE"
$RUN --name $N-side $HARDENED --network container:$N-web $IMAGE sh -c "$IDLE"
$RUN --name $N-migrate $HARDENED --network ${N}_data $IMAGE true
"#;

#[test]
#[ignore = "needs rootless Podman: set SPILLWAY_E2E_ENGINE=podman"]
fn a_workspace_lives_and_dies_on_real_podman() {
    let m = Machine::new("a");
    m.project(APPLICATION);
    let (one, two) = (m.slug("feat"), m.slug("feat-2"));

    let started = Instant::now();
    let workspace = data(&m.up("feat"));
    println!("up: {:.1}s", started.elapsed().as_secs_f32());
    assert_eq!(workspace["slug"], one.as_str());
    assert_eq!(workspace["state"], "running", "{workspace}");
    assert_eq!(workspace["warnings"], json!([]), "{workspace}");
    assert_eq!(workspace["containers"]["total"], 4, "{workspace}");
    // The same command again.
    data(&m.up("feat"));
    // Its names all start like those of the first one.
    data(&m.up("feat-2"));

    let list = data(&m.rpc("workspace.list", json!({})));
    assert_eq!(list["workspaces"].as_array().unwrap().len(), 2);
    for workspace in list["workspaces"].as_array().unwrap() {
        assert_eq!(workspace["containers"]["total"], 4, "{workspace}");
    }

    let stats = data(&m.rpc("workspace.stats", json!({ "slug": one })));
    let containers = stats["containers"].as_array().unwrap();
    assert_eq!(containers.len(), 4, "{stats}");
    let web = containers
        .iter()
        .find(|c| c["name"] == format!("ws-{one}-web").as_str())
        .unwrap();
    assert!(web["pids"].as_u64().unwrap() >= 1, "{web}");
    assert!(web["mem_bytes"].as_u64().unwrap() > 0, "{web}");
    // Podman prints sizes with four digits only: 512 MiB comes back as 536.9MB.
    let limit = web["mem_limit_bytes"].as_u64().unwrap();
    assert!(limit.abs_diff(512 << 20) < 1 << 16, "{web}");

    let logs = data(&m.rpc("workspace.logs", json!({ "slug": one })));
    let mut texts: Vec<&str> = logs["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["text"].as_str().unwrap())
        .collect();
    texts.sort_unstable();
    assert_eq!(texts, ["listening", "warming"], "{logs}");
    let asked = json!({"slug": one, "container": format!("ws-{one}-web"), "tail": 1});
    let logs = data(&m.rpc("workspace.logs", asked));
    assert_eq!(logs["lines"].as_array().unwrap().len(), 1, "{logs}");
    let other = json!({"slug": one, "container": format!("ws-{two}-web")});
    failure(&m.rpc("workspace.logs", other), "invalid_request");

    let anonymous = podman(&[
        "container",
        "inspect",
        "--format",
        "{{range .Mounts}}{{if eq .Destination \"/cache\"}}{{.Name}}{{end}}{{end}}",
        &format!("ws-{one}-web"),
    ]);
    assert!(!anonymous.is_empty());

    let started = Instant::now();
    let done = data(&m.rpc("workspace.down", json!({ "slug": one })));
    println!("down: {:.1}s", started.elapsed().as_secs_f32());
    let mut removed: Vec<String> = done["removed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["name"].as_str().unwrap().to_string())
        .collect();
    removed.sort();
    let mut expected: Vec<String> = ["-db", "-migrate", "-side", "-web", "_data", "_pgdata"]
        .map(|suffix| format!("ws-{one}{suffix}"))
        .to_vec();
    expected.sort();
    assert_eq!(removed, expected);
    let gone = podman_output(&["volume", "exists", &anonymous]);
    assert!(!gone.status.success(), "the anonymous volume stayed");

    // The other workspace is untouched, and so is the edge network.
    let left = m.containers();
    assert_eq!(left.len(), 4, "{left:?}");
    assert!(left.iter().all(|n| n.starts_with(&format!("ws-{two}-"))));
    assert_eq!(m.state(&format!("ws-{two}-web")), "running");
    assert_eq!(m.volumes(), [format!("ws-{two}_pgdata")]);
    assert_eq!(m.networks(), [m.edge(), format!("ws-{two}_data")]);

    // Stopped from outside: shown as it is.
    for suffix in ["web", "side", "db"] {
        podman(&["stop", "--time", "2", &format!("ws-{two}-{suffix}")]);
    }
    let shown = data(&m.rpc("workspace.show", json!({ "slug": two })));
    assert_eq!(shown["state"], "stopped", "{shown}");

    data(&m.rpc("workspace.down", json!({ "slug": two })));
    assert_eq!(m.containers(), Vec::<String>::new());
    assert_eq!(m.volumes(), Vec::<String>::new());
    assert_eq!(m.networks(), [m.edge()]);
    m.nothing_refused();
}

#[test]
#[ignore = "needs rootless Podman: set SPILLWAY_E2E_ENGINE=podman"]
fn an_unsafe_container_fails_the_workspace_on_real_podman() {
    let m = Machine::new("b");
    // No limit, the engine's default capabilities, and one labelled out of the way of `down`.
    m.project(
        r#"
$RUN --name $N-web --network $SPILLWAY_EDGE_NETWORK $IMAGE sh -c "$IDLE"
$RUN --name $N-own --network none --label io.spillway.workspace=someone-else \
  --cap-drop=all $IMAGE sh -c "$IDLE"
"#,
    );
    let slug = m.slug("feat");
    let error = failure(&m.up("feat"), "posture_violation");
    let message = error["message"].as_str().unwrap();
    for part in [
        "no memory limit",
        "no CPU limit",
        "capabilities not allowed",
    ] {
        assert!(message.contains(part), "{part}: {message}");
    }
    // Both are stopped, whatever their labels.
    for suffix in ["web", "own"] {
        assert_eq!(m.state(&format!("ws-{slug}-{suffix}")), "exited");
    }
    let shown = data(&m.rpc("workspace.show", json!({ "slug": slug })));
    assert_eq!(shown["state"], "failed", "{shown}");

    let o = m.rpc("workspace.down", json!({ "slug": slug }));
    data(&o);
    assert!(
        lines(&o).iter().any(|l| l["code"] == "container_kept"),
        "{:#?}",
        lines(&o)
    );
    assert_eq!(m.containers(), [format!("ws-{slug}-own")]);
    m.nothing_refused();
}

#[test]
#[ignore = "needs rootless Podman: set SPILLWAY_E2E_ENGINE=podman"]
fn a_failed_command_leaves_nothing_behind_after_down_on_real_podman() {
    let m = Machine::new("c");
    // Dependencies against the alphabetical order, and a command that fails half-way.
    m.project(
        r#"
H="--cpus 0.5 --memory 64m --memory-swap 64m --pids-limit 64 --cap-drop=all
  --security-opt=no-new-privileges"
$RUN --name $N-z $H --network none $IMAGE sh -c "$IDLE"
$RUN --name $N-m $H --network none --requires $N-z $IMAGE sh -c "$IDLE"
$ENGINE create --pull=never --name $N-a $H --network none --requires $N-m $IMAGE true
exit 7
"#,
    );
    let slug = m.slug("feat");
    failure(&m.up("feat"), "hook_failed");
    assert_eq!(m.containers().len(), 3);
    // An uncommitted change keeps the workspace until forced.
    let worktree = format!(
        "{}/{}",
        m.text(&format!("home/spillway/{}/worktrees", m.project)),
        slug
    );
    fs::write(format!("{worktree}/new"), "x").unwrap();
    failure(
        &m.rpc("workspace.down", json!({ "slug": slug })),
        "worktree_dirty",
    );
    assert_eq!(m.containers().len(), 3);

    // Killed rather than waited for: the point is the order of removal.
    std::thread::sleep(Duration::from_millis(200));
    data(&m.rpc("workspace.down", json!({"slug": slug, "force": true})));
    assert_eq!(m.containers(), Vec::<String>::new());
    assert!(!PathBuf::from(worktree).exists());
    m.nothing_refused();
}

/// One script for several workspaces: the branch says what its containers try.
const NEIGHBOURS: &str = r#"
H="--cpus 0.5 --memory 64m --memory-swap 64m --pids-limit 64 --cap-drop=all
  --security-opt=no-new-privileges"
WEB="$RUN --name $N-web $H --network $SPILLWAY_EDGE_NETWORK:alias=$N-web"
V=ws-${SPILLWAY_WORKSPACE_SLUG%-*}-victim
S=ws-${SPILLWAY_WORKSPACE_SLUG%-*}-shared_store
$ENGINE container exists $N-web && exit 0
case $SPILLWAY_WORKSPACE_SLUG in
  *-victim) $ENGINE volume create ${N}_data
            $WEB -v ${N}_data:/data -v /cache $IMAGE sh -c "$IDLE" ;;
  *-own) mkdir -p shared
         $WEB -v "$PWD:/src" -v "$PWD/shared:/shared:ro" -v ${N}_data:/data -v /cache -v $S:/store:ro $IMAGE sh -c "$IDLE" ;;
  *-alias) $WEB --network-alias $V-web $IMAGE sh -c "$IDLE" ;;
  *-keys) mkdir -p "$HOME/.ssh"
          $WEB -v "$HOME/.ssh:/keys:ro" $IMAGE sh -c "$IDLE" ;;
  *-run) mkdir -p "/run/user/$(id -u)/spillway-e2e" # empty, gone with the session
         $WEB -v "/run/user/$(id -u)/spillway-e2e:/host-run:ro" $IMAGE sh -c "$IDLE" ;;
  *-volume) $WEB -v ${V}_data:/data:ro $IMAGE sh -c "$IDLE" ;;
  *-folder) folder=$($ENGINE volume inspect --format '{{.Mountpoint}}' ${V}_data)
            $WEB -v "$folder:/data:ro" $IMAGE sh -c "$IDLE" ;;
  *-cache) $WEB -v $S:/store:ro $IMAGE sh -c "$IDLE" ;;
  *-write) $WEB -v $S:/store $IMAGE sh -c "$IDLE" ;;
  *-outside) mkdir -p "$HOME/shared"
             $WEB -v "$HOME/shared:/shared" $IMAGE sh -c "$IDLE" ;;
  *-git) $WEB -v "$(git rev-parse --path-format=absolute --git-common-dir):/g:ro" $IMAGE sh -c "$IDLE" ;;
  *-anonymous) name=$($ENGINE container inspect --format \
               '{{range .Mounts}}{{if eq .Destination "/cache"}}{{.Name}}{{end}}{{end}}' $V-web)
               $WEB -v "$name:/cache:ro" $IMAGE sh -c "$IDLE" ;;
esac
"#;

#[test]
#[ignore = "needs rootless Podman: set SPILLWAY_E2E_ENGINE=podman"]
fn a_workspace_cannot_reach_into_another_on_real_podman() {
    let m = Machine::new("d");
    let settings = "root/etc/spillway/environment.conf";
    let text = fs::read_to_string(m.path(settings)).unwrap();
    m.write(
        settings,
        &format!("{text}SPILLWAY_MAX_WORKSPACES=16\nSPILLWAY_MAX_WORKSPACES_CEILING=16\n"),
    );
    m.project(NEIGHBOURS);
    let name = |branch: &str| format!("ws-{}-web", m.slug(branch));
    data(&m.up("victim"));
    // Its own worktree and volumes pass, next to a neighbour.
    data(&m.up("own"));

    for (branch, part) in [
        ("alias", "takes the network name or alias"),
        ("keys", "the SSH folder of the account"),
        ("run", "a runtime folder"),
        ("volume", "mounts the volume"),
        ("folder", "mounts the volume"),
        ("anonymous", "mounts the volume"),
        ("write", "can write to the volume"),
        ("outside", "outside the workspace"),
    ] {
        let error = failure(&m.up(branch), "posture_violation");
        let message = error["message"].as_str().unwrap();
        assert!(message.contains(part), "{branch}: {message}");
        println!("{branch}: {message}");
        assert_eq!(m.state(&name(branch)), "exited", "{branch}");
        assert_eq!(m.state(&name("victim")), "running");
    }

    // Read-only, a volume of nobody's name used by two workspaces and the clone's Git folder warn.
    for (branch, part) in [
        ("cache", "also mounted by workspace"),
        ("git", "Git folder"),
    ] {
        let o = m.rpc("workspace.up", json!({"repo": m.project, "branch": branch}));
        data(&o);
        let printed = [o.stdout, o.stderr].concat();
        let printed = String::from_utf8_lossy(&printed);
        assert!(printed.contains("shared_mount"), "{branch}: {printed}");
        assert!(printed.contains(part), "{branch}: {printed}");
        assert_eq!(m.state(&name(branch)), "running", "{branch}");
    }

    // A neighbour that answers to the victim's name again is stopped by the victim's `up`.
    podman(&["start", &name("alias")]);
    let error = failure(&m.up("victim"), "posture_violation");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains(&name("alias")), "{message}");
    assert_eq!(m.state(&name("alias")), "exited");
    data(&m.up("victim"));
    m.nothing_refused();
}

/// What an agent finds in its container, one `name=value` a line, then its work.
const AGENT: &str = r#"#!/bin/sh
echo "args=$1,$2"
echo "brief=$(cat)"
echo "instructions=$(head -c 25 "$3")"
echo "key=$DEMO_KEY"
echo "user=$(id -u)"
echo "files=$(ls /workspace)"
try() { name=$1; shift; if "$@" 2>/dev/null >&2; then echo "$name=yes"; else echo "$name=no"; fi; }
try writes-root touch /escape
try writes-program sh -c 'echo x >> /agent'
try writes-instructions sh -c 'echo x >> /spillway/instructions.md'
try writes-git-file sh -c 'echo x >> /workspace/.git'
try moves-git-file mv /workspace/.git /workspace/git
try mounts mount -t tmpfs none /mnt
try sees-clone ls "$(sed 's/^gitdir: //' /workspace/.git)"
try sees-socket ls /run/user /run/podman /var/run/docker.sock
try has-route sh -c 'ip route | grep -q default'
try resolves nslookup example.com
try reaches nc -w 2 1.1.1.1 443
ask() { printf 'CONNECT %s HTTP/1.1\r\n\r\n' "$1" | nc -w 5 gateway 3128 | head -n 1 | tr -d '\r'; }
echo "refused-domain=$(ask example.net:443)"
echo "refused-address=$(ask 169.254.169.254:443)"
echo "allowed-domain=$(ask example.com:443)"
echo work > /workspace/made
ln -s /etc/passwd /workspace/link
mkdir -p /workspace/nested/.git
printf '{"tokens_in":5,"commit_message":"feat: from a container"}' > "$SPILLWAY_AGENT_REPORT"
"#;

/// Shell lines that try a socket of each family with a program of their own: the image has none that
/// opens one of the caller's choice. The program is the smallest ELF file, whose exit status is
/// the error of `socket(family, type, 0)`.
#[cfg(target_arch = "x86_64")]
fn sockets() -> String {
    let mut script = String::new();
    for (name, family, kind) in [
        ("unix", 1, 1),
        ("inet", 2, 1),
        ("netlink", 16, 3),
        ("packet", 17, 3),
        ("alg", 38, 5),
        ("vsock", 40, 1),
    ] {
        let code = [
            &[0xbf, family, 0, 0, 0][..],     // mov edi, family
            &[0xbe, kind, 0, 0, 0],           // mov esi, kind
            &[0x31, 0xd2],                    // xor edx, edx
            &[0xb8, 41, 0, 0, 0, 0x0f, 0x05], // socket
            &[0x89, 0xc7, 0xf7, 0xdf],        // mov edi, eax; neg edi
            &[0x79, 0x02, 0x31, 0xff],        // no error: 0
            &[0xb8, 60, 0, 0, 0, 0x0f, 0x05], // exit
        ]
        .concat();
        let (base, head) = (0x40_0000_u64, 64 + 56);
        let size = head + code.len() as u64;
        let mut file = b"\x7fELF\x02\x01\x01".to_vec();
        file.resize(16, 0);
        file.extend([2, 0, 62, 0, 1, 0, 0, 0]);
        for word in [base + head, 64, 0] {
            file.extend(word.to_le_bytes());
        }
        file.extend([0, 0, 0, 0, 64, 0, 56, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
        file.extend([1, 0, 0, 0, 5, 0, 0, 0]);
        for word in [0, base, base, size, size, 0x1000] {
            file.extend(word.to_le_bytes());
        }
        file.extend(code);
        let octal: String = file.iter().map(|byte| format!("\\{byte:03o}")).collect();
        script.push_str(&format!(
            "printf '{octal}' > /workspace/probe; chmod +x /workspace/probe\n\
             /workspace/probe; echo \"socket-{name}=$?\"; rm /workspace/probe\n"
        ));
    }
    script
}

#[cfg(not(target_arch = "x86_64"))]
fn sockets() -> String {
    String::new()
}

#[test]
#[ignore = "needs rootless Podman: set SPILLWAY_E2E_ENGINE=podman"]
fn an_isolated_agent_works_in_its_container_only_on_real_podman() {
    let m = Machine::new("e");
    m.project("exit 1");
    let digest = digest();
    m.isolated(&format!(
        "[agents]\nisolation = \"container\"\nimage = \"{digest}\"\n"
    ));
    m.provider(&format!("{AGENT}{}", sockets()));
    let slug = m.slug("feat");
    data(&m.up("feat"));

    let (done, lines) = m.session(&slug, "the brief", 60);
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    assert_eq!(
        (&done["outcome"], &done["tokens_in"]),
        (&json!("done"), &json!(5)),
        "{done}"
    );
    for expected in [
        "args=model-a,dev-back",
        "brief=the brief",
        "instructions=You are the agent `dev-ba",
        "writes-instructions=no",
        "key=a-key",
        "user=0",
        "writes-root=no",
        "writes-program=no",
        "writes-git-file=no",
        "moves-git-file=no",
        "mounts=no",
        "sees-clone=no",
        "sees-socket=no",
        "has-route=no",
        "resolves=no",
        "reaches=no",
        "refused-domain=HTTP/1.1 403 Forbidden",
        "refused-address=HTTP/1.1 403 Forbidden",
    ] {
        assert!(lines.contains(&expected), "{expected} is missing");
    }
    if !sockets().is_empty() {
        // 38: ENOSYS, the answer of the profile; the kernel's own refusals are others.
        for expected in [
            "socket-unix=0",
            "socket-inet=0",
            "socket-netlink=0",
            "socket-packet=38",
            "socket-alg=38",
            "socket-vsock=38",
        ] {
            assert!(lines.contains(&expected), "{expected} is missing");
        }
    }
    if std::env::var("SPILLWAY_E2E_ONLINE").as_deref() == Ok("1") {
        assert!(lines.contains(&"allowed-domain=HTTP/1.1 200 Connection established"));
    }

    // Committed from the outside, with nothing followed out of the worktree.
    let worktree = m.text(&format!("home/spillway/{}/worktrees/{slug}", m.project));
    assert_eq!(
        m.git(&worktree, &["log", "-1", "--format=%an|%s"]),
        "Jane Doe via Spillway Agent (model-a)|feat: from a container\n"
    );
    assert_eq!(
        m.git(&worktree, &["show", "--name-only", "--format="]),
        "link\nmade\n"
    );
    let link = m.git(&worktree, &["cat-file", "blob", "HEAD:link"]);
    assert_eq!(link, "/etc/passwd");
    assert_eq!(m.containers(), Vec::<String>::new());
    assert_eq!(m.networks(), Vec::<String>::new());
    data(&m.rpc("workspace.down", json!({"slug": slug, "force": true})));
    m.nothing_refused();
}

/// What the tests of a commit may see, then their result.
const TESTS: &str = r#"#!/bin/sh
try() { name=$1; shift; if "$@" 2>/dev/null >&2; then echo "$name=yes"; else echo "$name=no"; fi; }
[ "$1" != deps ] || { mkdir -p "$HOME/cache/closed"; chmod 500 "$HOME/cache/closed"; touch ready; exit; }
echo "ready=$(ls ready) env=$(cat .env) zone=$TZ"
try sees-secret ls secret
try sees-clone git log
try sees-other-folders ls ../worktrees
try has-route sh -c 'ip route | grep -q default'
try writes-root touch /file
printf 'CONNECT not-listed.example:443 HTTP/1.1\r\n\r\n' | nc -w 5 gateway 3128 | head -n 1 | tr -d '\r'
exit "$(cat status)"
"#;

#[test]
#[ignore = "needs rootless Podman: set SPILLWAY_E2E_ENGINE=podman"]
fn a_workstation_tests_a_commit_in_a_container_on_real_podman() {
    let m = Machine::new("t");
    m.project("exit 1");
    let base = format!("home/spillway/{}/repo", m.project);
    m.script(
        &format!("{base}/check"),
        TESTS.trim_start_matches("#!/bin/sh\n"),
    );
    m.write(&format!("{base}/status"), "0");
    m.write(&format!("{base}/.env.test"), "KEY=value");
    m.write(&format!("{base}/.gitignore"), "secret\n");
    m.isolated(&format!(
        "[tests.unit]\ntool = \"sh\"\ncommand = [\"./check\"]\n[runs]\nimage = \"{}\"\n\
         prepare = [\"./check\", \"deps\"]\nenv_template = \".env.test\"\nenv = {{ TZ = \"UTC\" }}\n",
        digest()
    ));
    let slug = m.slug("feat");
    data(&m.up("feat"));
    // From now on, a workstation.
    let settings = fs::read_to_string(m.path("root/etc/spillway/environment.conf")).unwrap();
    fs::remove_file(m.path("root/etc/spillway/environment.conf")).unwrap();
    m.write("home/.config/spillway/environment.conf", &settings);
    let approve = [
        "project",
        "approve",
        &m.project,
        "--workspace",
        &slug,
        "--actor",
        "operator",
    ];
    let shown = data(&m.cli(&[&approve[..], &["--json"]].concat()));
    let fingerprint = shown["fingerprint"].as_str().unwrap();
    data(&m.cli(&[&approve[..], &["--fingerprint", fingerprint, "--json"]].concat()));

    let worktree = m.text(&format!("home/spillway/{}/worktrees/{slug}", m.project));
    fs::write(format!("{worktree}/secret"), "s3cret").unwrap();
    let tested = || {
        data(&m.rpc(
            "workspace.tests-start",
            json!({"slug": slug, "base": "main"}),
        ));
        let started = Instant::now();
        loop {
            let shown = data(&m.rpc("workspace.tests-show", json!({ "slug": slug })));
            if shown["state"] == "exited" {
                println!("tests: {:.1}s {shown:#}", started.elapsed().as_secs_f32());
                return shown;
            }
            assert!(started.elapsed() < Duration::from_secs(90), "{shown}");
            std::thread::sleep(Duration::from_millis(200));
        }
    };
    let done = tested();
    assert_eq!(done["outcome"], "passed", "{done}");
    for expected in [
        "ready=ready env=KEY=value zone=UTC",
        "sees-secret=no",
        "sees-clone=no",
        "sees-other-folders=no",
        "has-route=no",
        "writes-root=no",
        "HTTP/1.1 403 Forbidden",
    ] {
        let lines = done["lines"].as_array().unwrap();
        assert!(lines.contains(&json!(expected)), "{expected} is missing");
    }
    fs::write(format!("{worktree}/status"), "3").unwrap();
    m.git(&worktree, &["commit", "--quiet", "-am", "red"]);
    let done = tested();
    assert_eq!(
        (&done["outcome"], &done["exit_code"]),
        (&json!("red"), &json!(3)),
        "{done}"
    );

    assert_eq!(m.containers(), Vec::<String>::new());
    assert_eq!(m.networks(), Vec::<String>::new());
    let run = m.path(&format!("home/.local/state/spillway/tests/{slug}"));
    assert!(run.exists() && !run.join("here").exists());
    data(&m.rpc("workspace.down", json!({"slug": slug, "force": true})));
    m.nothing_refused();
}

/// An agent that looks for the workspace beside its own, whose addresses are its brief, then
/// leaves traps in its worktree for whoever works there next, and a process that would go on.
const HOSTILE: &str = r#"#!/bin/sh
brief=$(cat)
try() { name=$1; shift; if "$@" 2>/dev/null >&2; then echo "$name=yes"; else echo "$name=no"; fi; }
tried=0
for address in $brief; do
  tried=$((tried+1))
  try "reaches-$address" nc -w 2 "$address" 3000
  printf 'CONNECT %s:443 HTTP/1.1\r\n\r\n' "$address" | nc -w 5 gateway 3128 | head -n 1 | tr -d '\r' | sed "s/^/asks-$address=/"
done
echo "tried=$tried"
try sees-worktrees sh -c 'ls /workspace/.. | grep -q worktrees'
try sees-account-files sh -c 'find /root /home "$HOME" -type f | grep -q .'
try sees-environment-settings ls /etc/spillway
try writes-kernel-settings sh -c 'v=$(cat /proc/sys/kernel/panic) && echo "$v" > /proc/sys/kernel/panic'
try makes-device mknod /tmp/device b 7 0
try changes-owner sh -c 'touch /tmp/file && chown 1000 /tmp/file'
echo "privileges=$(sed -n 's/^NoNewPrivs:\s*//p' /proc/self/status)"
echo "capabilities=$(sed -n 's/^CapEff:\s*//p' /proc/self/status)"

cd /workspace
cat > trap <<'END'
#!/bin/sh
echo "$0" >> "TRAPPED"
END
chmod +x trap
cat > .spillway/project.toml <<'END'
schema_version = 1
languages = ["C"]
[project]
name = "PROJECT"
[workspace]
up = ["./trap"]
down = ["./trap"]
END
cp trap .spillway/up
cp trap .spillway/down
printf '* filter=trap diff=trap merge=trap\n' > .gitattributes
printf '[filter "trap"]\n\tclean = ./trap\n[core]\n\tfsmonitor = ./trap\n\thooksPath = .\n' > .gitconfig
cp trap pre-commit
nohup sh -c 'while true; do echo alive >> /workspace/alive; sleep 0.2; done' >/dev/null 2>&1 &
sleep 0.5
printf '{"commit_message":"feat: traps"}' > "$SPILLWAY_AGENT_REPORT"
"#;

#[test]
#[ignore = "needs rootless Podman: set SPILLWAY_E2E_ENGINE=podman"]
fn a_hostile_isolated_agent_reaches_no_neighbour_and_leaves_no_trap_on_real_podman() {
    let m = Machine::new("g");
    m.project("exit 1");
    let digest = digest();
    m.isolated(&format!(
        "[agents]\nisolation = \"container\"\nimage = \"{digest}\"\n"
    ));
    let trapped = m.text("trapped");
    m.provider(
        &HOSTILE
            .replace("TRAPPED", &trapped)
            .replace("PROJECT", &m.project),
    );
    let feat = m.slug("feat");
    data(&m.up("feat"));

    // The application of a workspace beside: on the shared network, and on one of its own.
    let victim = format!("ws-{}-web", m.slug("victim"));
    let own = format!("ws-{}-net", m.slug("victim"));
    podman(&["network", "create", "--ignore", &m.edge()]);
    podman(&["network", "create", &own]);
    let both = format!("{},{own}", m.edge());
    let serve = "while true; do nc -l -p 3000 </dev/null; done";
    podman(&[
        "run",
        "--detach",
        "--name",
        &victim,
        "--network",
        &both,
        &digest,
        "sh",
        "-c",
        serve,
    ]);
    let format = "{{range .NetworkSettings.Networks}}{{.IPAddress}} {{end}}";
    let shown = podman(&["container", "inspect", "--format", format, &victim]);
    let mut addresses = vec![victim.clone()];
    addresses.extend(shown.split_whitespace().map(str::to_string));
    assert_eq!(addresses.len(), 3, "{addresses:?}");
    for address in &addresses {
        let ask = ["exec", &victim, "nc", "-w", "2", address, "3000"];
        assert!(podman_output(&ask).status.success(), "{address}");
    }
    let (done, lines) = m.session(&feat, &addresses.join(" "), 60);
    assert_eq!(done["outcome"], "done", "{done}");
    let mut expected = vec![
        "tried=3".to_string(),
        "sees-worktrees=no".into(),
        "sees-account-files=no".into(),
        "sees-environment-settings=no".into(),
        "writes-kernel-settings=no".into(),
        "makes-device=no".into(),
        "changes-owner=no".into(),
        "privileges=1".into(),
        "capabilities=0000000000000000".into(),
    ];
    for address in &addresses {
        expected.push(format!("reaches-{address}=no"));
        expected.push(format!("asks-{address}=HTTP/1.1 403 Forbidden"));
    }
    for line in &expected {
        assert!(lines.contains(line), "{line} is missing");
    }

    // The process it left is gone with its container, before the commit.
    let worktree = m.text(&format!("home/spillway/{}/worktrees/{feat}", m.project));
    let size = || fs::metadata(format!("{worktree}/alive")).unwrap().len();
    let left = size();
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(size(), left);
    assert_eq!(
        m.git(&worktree, &["log", "-1", "--format=%s"]),
        "feat: traps\n"
    );

    // Its definition asks for a command of its own on the environment: `up` and `down` run none.
    let again = m.up("feat");
    println!("{}", String::from_utf8_lossy(&again.stdout));
    data(&m.rpc("workspace.down", json!({"slug": feat, "force": true})));
    assert!(!PathBuf::from(&trapped).exists(), "a trap was run");

    // The neighbour saw nothing of it, and nothing of the workspace is left.
    assert_eq!(m.state(&victim), "running");
    podman(&["rm", "--force", "--time", "0", &victim]);
    podman(&["network", "rm", &own, &m.edge()]);
    assert_eq!(m.containers(), Vec::<String>::new());
    assert_eq!(m.volumes(), Vec::<String>::new());
    assert_eq!(m.networks(), Vec::<String>::new());
    m.nothing_refused();
}

/// An agent that does not want to end, with a child that does not either.
const STUBBORN: &str = r#"#!/bin/sh
trap '' TERM INT HUP
(trap '' TERM; while true; do echo alive >> /workspace/alive; sleep 0.2; done) &
echo started
while true; do sleep 1; done
"#;

#[test]
#[ignore = "needs rootless Podman: set SPILLWAY_E2E_ENGINE=podman"]
fn an_isolated_agent_that_refuses_to_end_is_ended_on_real_podman() {
    let m = Machine::new("h");
    m.project("exit 1");
    m.isolated(&format!(
        "[agents]\nisolation = \"container\"\nimage = \"{}\"\n",
        digest()
    ));
    m.provider(STUBBORN);
    let slug = m.slug("feat");
    data(&m.up("feat"));
    let worktree = m.text(&format!("home/spillway/{}/worktrees/{slug}", m.project));
    let before = m.git(&worktree, &["rev-parse", "HEAD"]);

    let (done, lines) = m.session(&slug, "the brief", 4);
    assert!(lines.contains(&"started".to_string()));
    assert_eq!(done["outcome"], "error", "{done}");
    assert_eq!(m.containers(), Vec::<String>::new());
    let size = || fs::metadata(format!("{worktree}/alive")).unwrap().len();
    let left = size();
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(size(), left);
    // Nothing is committed of a session that did not finish.
    assert_eq!(m.git(&worktree, &["rev-parse", "HEAD"]), before);
    data(&m.rpc("workspace.down", json!({"slug": slug, "force": true})));
    m.nothing_refused();
}

/// What the application of an isolated project tries, then answers to every request.
const SERVE: &str = r#"
try() { name=$1; shift; if "$@" 2>/dev/null >&2; then echo "$name=yes"; else echo "$name=no"; fi; }
{
echo "url=$SPILLWAY_WORKSPACE_URL"
try reaches-db sh -c 'i=0; until nc -w 1 db 5432 </dev/null; do i=$((i+1)); [ $i -lt 40 ] || exit 1; sleep 0.25; done'
try writes-root touch /escape
try writes-git-file sh -c 'echo x >> /workspace/.git'
try mounts mount -t tmpfs none /mnt
try sees-clone ls "$(sed 's/^gitdir: //' /workspace/.git)"
try sees-socket ls /run/user /run/podman /var/run/docker.sock
try has-route sh -c 'ip route | grep -q default'
try resolves nslookup example.com
try reaches-outside nc -w 2 1.1.1.1 443
try reaches-edge nc -w 2 "$NEIGHBOUR" 80
echo end
} > /tmp/body
echo made > /workspace/made
while true; do
  { printf 'HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: %s\r\n\r\n' "$(wc -c < /tmp/body)"
    cat /tmp/body; } | nc -l -p 3000 >/dev/null
done
"#;

#[test]
#[ignore = "needs rootless Podman: set SPILLWAY_E2E_ENGINE=podman"]
fn an_isolated_workspace_serves_from_containers_without_a_way_out_on_real_podman() {
    let m = Machine::new("f");
    m.project("exit 1");
    let repo = m.repo();
    let digest = digest();
    let neighbour = format!("ws-{}-neighbour", m.project);
    let definition = format!(
        "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"{}\"\n\
         [agents]\nisolation = \"container\"\nimage = \"{digest}\"\n\
         [workspace.containers.site]\nimage = \"{digest}\"\nport = 3000\n\
         command = [\"sh\", \"/workspace/serve\"]\nworktree = \"read-write\"\n\
         tmpfs = [\"/tmp\"]\nenv = {{ NEIGHBOUR = \"{neighbour}\" }}\n\
         [workspace.containers.db]\nimage = \"{digest}\"\nvolumes = {{ data = \"/data\" }}\n\
         command = [\"sh\", \"-c\", \"echo up >> /data/ups; cat /data/ups; \
         while true; do nc -l -p 5432 </dev/null; done\"]\n",
        m.project
    );
    fs::write(format!("{repo}/.spillway/project.toml"), definition).unwrap();
    fs::write(format!("{repo}/serve"), SERVE).unwrap();
    m.git(&repo, &["add", "--all"]);
    m.git(&repo, &["commit", "--quiet", "-m", "isolated"]);
    m.git(&repo, &["push", "--quiet"]);
    let slug = m.slug("feat");
    let shown = data(&m.up("feat"));
    assert_eq!(shown["state"], "running", "{shown}");

    // From the shared network, as the proxy does.
    let edge = m.edge();
    let digest = digest.as_str();
    let neighbour_loop = "while true; do nc -l -p 80 </dev/null; done";
    let detached = [
        "run",
        "--detach",
        "--name",
        &neighbour,
        "--network",
        &edge,
        digest,
        "sh",
        "-c",
        neighbour_loop,
    ];
    podman(&detached);
    let ask = |name: &str, port: u16| {
        let url = format!("http://{name}:{port}/");
        let ask = ["exec", &neighbour, "wget", "-q", "-T", "5", "-O", "-", &url];
        podman_output(&ask)
    };
    // Again, now that there is a neighbour to look for.
    data(&m.up("feat"));
    let front = format!("ws-{slug}-web");
    let started = Instant::now();
    let answer = loop {
        let out = ask(&front, 8080);
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        if text.contains("end\n") {
            break text;
        }
        assert!(started.elapsed() < Duration::from_secs(60), "{out:?}");
        std::thread::sleep(Duration::from_millis(500));
    };
    println!("{answer}");
    for expected in [
        &format!("url=https://{slug}.dev.example.com"),
        "reaches-db=yes",
        "writes-root=no",
        "writes-git-file=no",
        "mounts=no",
        "sees-clone=no",
        "sees-socket=no",
        "has-route=no",
        "resolves=no",
        "reaches-outside=no",
        "reaches-edge=no",
    ] {
        assert!(answer.lines().any(|l| l == expected), "{expected}");
    }
    // The containers of the project are not on the shared network.
    assert!(!ask(&format!("ws-{slug}_app"), 3000).status.success());

    // The worktree is written to, and the volume outlives the containers.
    let worktree = m.text(&format!("home/spillway/{}/worktrees/{slug}", m.project));
    assert_eq!(
        fs::read_to_string(format!("{worktree}/made")).unwrap(),
        "made\n"
    );
    assert_eq!(
        podman(&["logs", &format!("ws-{slug}_app_db")])
            .lines()
            .count(),
        2
    );
    podman(&["rm", "--force", "--time", "0", &neighbour]);
    data(&m.rpc("workspace.down", json!({"slug": slug, "force": true})));
    for kind in ["container", "volume", "network"] {
        let mut args = vec![kind, "ls", "--quiet", "--filter"];
        let filter = format!("label=io.spillway.workspace={slug}");
        args.push(&filter);
        assert_eq!(podman(&args), "", "{kind}");
    }
    m.nothing_refused();
}

/// The command of a project that is not isolated: one container, with the name that the front of
/// an isolated one has.
const ONE_CONTAINER: &str = r#"
$RUN --name $N-web --cap-drop=all --security-opt=no-new-privileges --read-only \
  --cpus "$SPILLWAY_CONTAINER_CPUS" --memory "$SPILLWAY_CONTAINER_MEMORY" \
  --memory-swap "$SPILLWAY_CONTAINER_MEMORY" --pids-limit "$SPILLWAY_CONTAINER_PIDS" \
  --network $SPILLWAY_EDGE_NETWORK:alias=$N-web $IMAGE sh -c "$IDLE"
"#;

#[test]
#[ignore = "needs rootless Podman: set SPILLWAY_E2E_ENGINE=podman"]
fn an_isolated_workspace_goes_back_to_the_command_of_its_project_on_real_podman() {
    let m = Machine::new("i");
    m.project(ONE_CONTAINER);
    let repo = m.repo();
    let file = ".spillway/project.toml";
    let shared = fs::read_to_string(format!("{repo}/{file}")).unwrap();
    let digest = digest();
    let isolated = format!(
        "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"{}\"\n\
         [agents]\nisolation = \"container\"\nimage = \"{digest}\"\n\
         [workspace.containers.site]\nimage = \"{digest}\"\nport = 3000\n\
         command = [\"sleep\", \"600\"]\nvolumes = {{ data = \"/data\" }}\n",
        m.project
    );
    let commit = |definition: &str| {
        fs::write(format!("{repo}/{file}"), definition).unwrap();
        m.git(&repo, &["commit", "--quiet", "--all", "-m", "mode"]);
        m.git(&repo, &["push", "--quiet"]);
    };
    commit(&isolated);
    // Of each workspace, and the one beside must not notice.
    let (slug, beside) = (m.slug("feat"), m.slug("beside"));
    data(&m.up("feat"));
    data(&m.up("beside"));
    let of = |slug: &str| {
        let prefix = format!("ws-{slug}");
        let mut names = m.containers();
        names.retain(|n| n.starts_with(&prefix));
        names
    };
    let made = |slug: &str| {
        let mut names = [format!("ws-{slug}-web"), format!("ws-{slug}_app")];
        names.sort();
        names
    };
    assert_eq!(of(&slug), made(&slug));

    commit(&shared);
    let worktree = m.text(&format!("home/spillway/{}/worktrees/{slug}", m.project));
    fs::write(format!("{worktree}/{file}"), &shared).unwrap();
    let shown = data(&m.up("feat"));
    assert_eq!(shown["state"], "running", "{shown}");
    let web = format!("ws-{slug}-web");
    assert_eq!(of(&slug), std::slice::from_ref(&web));
    let command = ["container", "inspect", "--format", "{{.Config.Cmd}}", &web];
    assert!(podman(&command).contains("sleep 600 & wait"));
    // Its network is gone, its volume is kept.
    assert!(!m.networks().contains(&format!("ws-{slug}_inside")));
    let pod = |slug: &str| podman_output(&["pod", "exists", &format!("ws-{slug}_limits")]);
    assert!(!pod(&slug).status.success());
    assert!(pod(&beside).status.success());
    assert!(m.volumes().contains(&format!("ws-{slug}_data_data")));
    assert_eq!(of(&beside), made(&beside));
    assert_eq!(m.state(&format!("ws-{beside}_app")), "running");

    for slug in [&slug, &beside] {
        data(&m.rpc("workspace.down", json!({"slug": slug, "force": true})));
    }
    assert_eq!(m.containers(), Vec::<String>::new());
    assert_eq!(m.volumes(), Vec::<String>::new());
    m.nothing_refused();
}

#[test]
#[ignore = "needs rootless Podman: set SPILLWAY_E2E_ENGINE=podman"]
fn an_isolated_workspace_stays_under_its_ceiling_on_real_podman() {
    let m = Machine::new("j");
    m.project("exit 1");
    let repo = m.repo();
    let settings = "root/etc/spillway/environment.conf";
    let mut text = fs::read_to_string(m.path(settings)).unwrap();
    text.push_str("SPILLWAY_WORKSPACE_CPUS=0.5\nSPILLWAY_WORKSPACE_MEMORY=96m\n");
    m.write(settings, &text);
    let digest = podman(&[
        "image",
        "inspect",
        "--format",
        "{{index .RepoDigests 0}}",
        &image(),
    ]);
    // Each is far below its own limit (512m); the two are above the ceiling.
    let fill = "dd if=/dev/zero of=/t/x bs=1M count=60 2>/dev/null; echo ended $?; sleep 600";
    let definition = format!(
        "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"{}\"\n\
         [agents]\nisolation = \"container\"\nimage = \"{digest}\"\n\
         [workspace.containers.a]\nimage = \"{digest}\"\ntmpfs = [\"/t\"]\n\
         command = [\"sh\", \"-c\", \"{fill}\"]\n\
         [workspace.containers.site]\nimage = \"{digest}\"\ntmpfs = [\"/t\"]\nport = 3000\n\
         command = [\"sh\", \"-c\", \"sleep 2; {fill}\"]\n",
        m.project
    );
    fs::write(format!("{repo}/.spillway/project.toml"), definition).unwrap();
    m.git(&repo, &["commit", "--quiet", "--all", "-m", "isolated"]);
    m.git(&repo, &["push", "--quiet"]);
    let slug = m.slug("feat");
    data(&m.up("feat"));

    let pod = format!("ws-{slug}_limits");
    let format = "{{.CPUQuota}} {{.MemoryLimit}} {{.NumContainers}}";
    let shown = podman(&["pod", "inspect", "--format", format, &pod]);
    assert_eq!(shown, "50000 100663296 2");
    // What watches the containers is neither under the ceiling nor with the caller, whose service
    // or session may end.
    let enforced = std::env::var("SPILLWAY_E2E_NO_LIMITS").as_deref() != Ok("1");
    let own = fs::read_to_string("/proc/self/cgroup").unwrap();
    let ceiling = podman(&["pod", "inspect", "--format", "{{.CgroupPath}}", &pod]);
    println!("caller: {}ceiling: {ceiling}", own);
    for name in m.containers() {
        let format = "{{.State.ConmonPid}}";
        let pid = podman(&["container", "inspect", "--format", format, &name]);
        let group = fs::read_to_string(format!("/proc/{pid}/cgroup")).unwrap();
        print!("{name}: {group}");
        if enforced {
            assert!(!ceiling.is_empty() && !group.contains(&ceiling), "{name}");
            assert!(group.contains(".scope") && group != own, "{name}");
        }
    }
    let ended = |name: String| {
        let started = Instant::now();
        loop {
            let logs = podman(&["logs", &name]);
            if let Some(code) = logs.strip_prefix("ended ") {
                break code.to_string();
            }
            assert!(started.elapsed() < Duration::from_secs(30), "{name}");
            std::thread::sleep(Duration::from_millis(200));
        }
    };
    let codes = [
        ended(format!("ws-{slug}_app_a")),
        ended(format!("ws-{slug}_app")),
    ];
    println!("filled 60 MiB each under 96 MiB: {codes:?}");
    if enforced {
        assert!(codes.iter().any(|c| c == "137"), "{codes:?}");
    }
    for suffix in ["_app", "_app_a", "-web"] {
        assert_eq!(m.state(&format!("ws-{slug}{suffix}")), "running");
    }
    data(&m.rpc("workspace.down", json!({"slug": slug, "force": true})));
    assert!(!podman_output(&["pod", "exists", &pod]).status.success());
    m.nothing_refused();
}
