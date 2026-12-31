//! `workspace.*`, `worktree.*` and `route.*` through the built binary, on a throwaway machine:
//! a temporary `/` and home folder, real Git on temporary repositories, and a fake engine,
//! proxy probe and `claude-trust`. No real container, repository or setting is touched.
#![cfg(all(unix, debug_assertions))]

#[path = "../../spillway-common/tests/support/executable.rs"]
mod executable;

use executable::write_executable;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{json, Value};
use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_spillway-env");
const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../spillway-engine/tests/fixtures"
);
const SETTINGS: &str = "SPILLWAY_ENV_NAME=dev-server-1\nSPILLWAY_DEV_DOMAIN=dev.example.com\n\
                        SPILLWAY_OPERATOR=Jane Doe\n";
const DEFINITION: &str = "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"demo\"\n\
                          [workspace]\nup = [\".spillway/up\", \"one two\", \"$HOME;x\"]\n\
                          down = [\".spillway/down\"]\ntimeout_seconds = 20\n";

/// The user ids the program is told: the agents' account, and an operator account when the tests
/// run as root, which cannot be one.
const AGENT_UID: u32 = 54321;
const OPERATOR_UID: u32 = 54322;
const APPROVALS: &str = "root/var/lib/spillway/operator/approvals.json";

struct Machine {
    dir: TempDir,
    /// The owner of the files of the tests stands for the operator.
    operator: u32,
}

/// How a fake container is set up.
struct Container {
    name: &'static str,
    label: Option<&'static str>,
    memory: u64,
    restart: &'static str,
}

const WEB: Container = Container {
    name: "web",
    label: None,
    memory: 1 << 29,
    restart: "no",
};

impl Machine {
    /// A remote environment with one project, `demo`.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let operator = match fs::metadata(dir.path()).unwrap().uid() {
            0 => OPERATOR_UID,
            uid => uid,
        };
        let m = Self { dir, operator };
        for folder in ["root", "home", "programs", "engine/containers"] {
            fs::create_dir_all(m.path(folder)).unwrap();
        }
        m.write("root/etc/spillway/environment.conf", SETTINGS);
        m.write("root/etc/spillway/layout-version", "6\n");
        m.accounts();
        let folder = m.path("root/var/lib/spillway/operator");
        fs::create_dir_all(&folder).unwrap();
        for folder in [&folder, folder.parent().unwrap()] {
            fs::set_permissions(folder, fs::Permissions::from_mode(0o755)).unwrap();
        }
        m.fake_engine();
        m.program("git", "exec /usr/bin/git \"$@\"");
        m.program("claude-trust", "exit 0");
        m.program(
            "curl",
            &format!("cat '{}' 2>/dev/null || printf 200", m.text("status")),
        );
        m.project("demo", Some(DEFINITION));
        data(&m.approve(&[]));
        m
    }

    fn accounts(&self) {
        let uid = self.operator;
        self.write(
            "root/etc/passwd",
            &format!(
                "spillway-agent:x:{AGENT_UID}:{AGENT_UID}::/home/a:/bin/sh\n\
                 spillway-operator:x:{uid}:{uid}::/home/o:/bin/sh\n"
            ),
        );
    }

    /// `project approve demo`: the agents' account hands a copy over, the operator reads it, then
    /// approves what was read.
    fn approve(&self, more: &[&str]) -> Output {
        self.approve_project("demo", more)
    }

    fn approve_project(&self, project: &str, more: &[&str]) -> Output {
        let copy = self.review(&[&[project], more].concat());
        let shown = data(&self.operator(&["--from", &copy, "--json"]));
        assert_eq!(shown["approved"], false);
        let fingerprint = shown["fingerprint"].as_str().unwrap();
        self.operator(&["--from", &copy, "--fingerprint", fingerprint, "--json"])
    }

    /// `project review` under the agents' account, kept in a file.
    fn review(&self, args: &[&str]) -> String {
        let o = self.cli(&[&["project", "review", "--contents", "--json"], args].concat());
        data(&o);
        self.write("copy.json", &stdout(&o));
        self.text("copy.json")
    }

    /// `project approve` under the operator account, which declares nothing.
    fn operator(&self, args: &[&str]) -> Output {
        self.command(&[&["project", "approve"], args].concat())
            .env("SPILLWAY_TEST_UID", self.operator.to_string())
            .env("HOME", self.path("home-operator"))
            .output()
            .unwrap()
    }

    fn forget_approvals(&self) {
        fs::remove_file(self.path(APPROVALS)).unwrap();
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

    fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.path(relative)).unwrap_or_default()
    }

    fn script(&self, relative: &str, body: &str) {
        write_executable(&self.path(relative), &format!("#!/bin/sh\n{body}\n"));
    }

    fn program(&self, name: &str, body: &str) {
        self.script(&format!("programs/{name}"), body);
    }

    /// Containers are files; every call that changes something is logged.
    fn fake_engine(&self) {
        let engine = self.text("engine");
        self.program(
            "engine",
            &format!(
                r#"E='{engine}'
for last; do :; done
# A busy machine: one kind of call takes longer than a read may.
[ "$(cat "$E/slow" 2>/dev/null)" != "$1" ] || sleep 16
case "$1 $2" in
  "version "*) cat '{FIXTURES}/version.json' ;;
  "info "*) sed 's|/usr/share/containers/seccomp.json|{FIXTURES}/seccomp.json|' '{FIXTURES}/info.json' ;;
  "network ls") echo '[{{"name":"edge"}},{{"name":"ws-demo-feat_default"}},{{"name":"ws-demo-feat-2_default"}}]' ;;
  "volume ls") echo '[]' ;;
  "network rm") echo "network $last" >> "$E/log"; echo "$last" ;;
  "ps "*) printf '['; sep=
     for f in "$E"/containers/*; do [ -f "$f" ] || continue; printf '%s' "$sep"; cat "$f"; sep=,; done
     echo ']' ;;
  "inspect "*) cat "$E/inspect-$last" ;;
  "container inspect") ;;
  "update "*) [ ! -e "$E/no-update" ] || {{ echo "Error: unknown flag" >&2; exit 125; }}
     echo "update $last" >> "$E/log" ;;
  "stop "*) echo "stop $last" >> "$E/log" ;;
  "rm "*) echo "rm $last" >> "$E/log"; rm -f "$E/containers/$last"; echo "$last" ;;
  "stats "*) cat "$E/stats" ;;
  "logs "*) echo '2026-01-02T03:04:05Z listening on :80' ;;
  *) echo "Error: unexpected $*" >&2; exit 1 ;;
esac"#
            ),
        );
    }

    /// The shell lines that make the engine hold one container, as a project command would.
    fn start(&self, slug: &str, container: &Container) -> String {
        let name = format!("ws-{slug}-{}", container.name);
        let id = id_of(&name);
        let labels = container
            .label
            .map_or(json!({}), |slug| json!({"io.spillway.workspace": slug}));
        let listed = json!({"Id": id, "Names": [name], "Labels": labels, "State": "running",
                            "Networks": [], "Created": 1});
        let inspected = json!([{
            "Name": name, "State": {"OOMKilled": false, "ExitCode": 0},
            "EffectiveCaps": [], "Mounts": [],
            "Config": {"Hostname": "0123456789ab"}, "NetworkSettings": {"Networks": {}},
            "HostConfig": {
                "Privileged": false, "RestartPolicy": {"Name": container.restart}, "NetworkMode": "bridge", "PidMode": "private",
                "IpcMode": "private", "UTSMode": "private", "CapAdd": [],
                "SecurityOpt": ["no-new-privileges"], "ReadonlyRootfs": true,
                "Memory": container.memory, "MemorySwap": container.memory,
                "NanoCpus": 1_000_000_000u64, "PidsLimit": 64,
                "Devices": [], "PortBindings": {}
            }
        }]);
        let engine = self.text("engine");
        format!(
            "printf '%s' '{listed}' > '{engine}/containers/{id}'\n\
             printf '%s' '{inspected}' > '{engine}/inspect-{id}'\n"
        )
    }

    fn repo(&self, project: &str) -> String {
        self.text(&format!("home/spillway/{project}/repo"))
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

    /// A clone whose commands record what they receive and start one `web` container.
    fn project(&self, name: &str, definition: Option<&str>) {
        let repo = self.repo(name);
        fs::create_dir_all(&repo).unwrap();
        self.git(&repo, &["init", "--quiet", "--initial-branch=main"]);
        if let Some(definition) = definition {
            let base = format!("home/spillway/{name}/repo/.spillway");
            self.write(&format!("{base}/project.toml"), definition);
            self.hooks(name, "");
        }
        self.write(&format!("home/spillway/{name}/repo/README"), "x\n");
        self.commit(&repo);
    }

    /// Replace the `up` command: `body` runs after the recording.
    fn hooks(&self, project: &str, body: &str) {
        let base = format!("home/spillway/{project}/repo/.spillway");
        let record = self.text("received");
        let body = if body.is_empty() {
            format!(
                "case $SPILLWAY_WORKSPACE_SLUG in\n\
                 demo-feat) {}\n;; demo-feat-2) {}\n;; esac",
                self.start("demo-feat", &WEB),
                self.start("demo-feat-2", &WEB)
            )
        } else {
            body.to_string()
        };
        self.script(
            &format!("{base}/up"),
            &format!("{{ printf '%s|' \"$@\"; echo; env; }} > '{record}'\necho building\n{body}"),
        );
        self.script(&format!("{base}/down"), "echo stopping");
    }

    fn commit(&self, repo: &str) {
        self.git(repo, &["add", "--all"]);
        self.git(repo, &["commit", "--quiet", "--allow-empty", "-m", "c"]);
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(BIN);
        command
            .args(args)
            .env_clear()
            .env("HOME", self.path("home"))
            .env("SPILLWAY_TEST_ROOT", self.path("root"))
            .env("SPILLWAY_TEST_PROGRAMS", self.path("programs"))
            .env("SPILLWAY_TEST_UID", AGENT_UID.to_string())
            .env("SPILLWAY_TEST_WAIT_SECONDS", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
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
        self.rpc("workspace.up", json!({"repo": "demo", "branch": branch}))
    }

    fn show(&self, slug: &str) -> Value {
        data(&self.rpc("workspace.show", json!({ "slug": slug })))
    }

    fn worktree(&self, slug: &str) -> PathBuf {
        self.path(&format!("home/spillway/demo/worktrees/{slug}"))
    }

    fn route(&self, slug: &str) -> PathBuf {
        self.path(&format!(
            "home/.config/spillway/traefik/routes/ws-{slug}.yml"
        ))
    }

    fn containers(&self) -> usize {
        fs::read_dir(self.path("engine/containers"))
            .unwrap()
            .count()
    }
}

fn id_of(name: &str) -> String {
    let sum = name.bytes().fold(7u64, |h, b| {
        h.wrapping_mul(1_099_511_628_211) ^ u64::from(b)
    });
    format!("{sum:016x}").repeat(4)
}

fn lines(o: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|_| panic!("not JSON: {l}")))
        .collect()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[track_caller]
fn data(o: &Output) -> Value {
    let last = lines(o).pop().expect("a result line");
    assert_eq!(
        (o.status.code(), &last["ok"]),
        (Some(0), &json!(true)),
        "{last} {}",
        String::from_utf8_lossy(&o.stderr)
    );
    last["data"].clone()
}

#[track_caller]
fn failure(o: &Output, code: &str) -> Value {
    let last = lines(o).pop().expect("a result line");
    assert_eq!(last["error"]["code"], code, "{last}");
    assert_ne!(o.status.code(), Some(0));
    last["error"].clone()
}

#[track_caller]
fn text(o: &Output, parts: &[&str]) {
    let out = stdout(o);
    assert_eq!(
        o.status.code(),
        Some(0),
        "{out}{}",
        String::from_utf8_lossy(&o.stderr)
    );
    for part in parts {
        assert!(out.contains(part), "{part:?} not in {out:?}");
    }
}

#[test]
fn up_creates_the_worktree_runs_the_command_and_routes() {
    let m = Machine::new();
    let o = m.up("feat");
    let workspace = data(&o);
    assert_eq!(workspace["slug"], "demo-feat");
    assert_eq!(workspace["project"], "demo");
    assert_eq!(workspace["url"], "https://demo-feat.dev.example.com");
    assert_eq!(workspace["state"], "running");
    assert_eq!(workspace["step"], Value::Null);
    assert_eq!(workspace["error"], Value::Null);
    assert_eq!(workspace["warnings"], json!([]));
    assert_eq!(workspace["containers"], json!({"running": 1, "total": 1}));
    assert_eq!(workspace["created_by"], "orchestrator");
    let events = lines(&o);
    let steps: Vec<_> = events.iter().filter_map(|e| e["step"].as_str()).collect();
    assert_eq!(steps, ["worktree", "hook", "route", "wait"]);
    assert!(events
        .iter()
        .any(|e| e["event"] == "output" && e["line"] == "building"));
    assert!(m.worktree("demo-feat").join("README").is_file());
    // What `repo.remove` and `repo.move` look for: a state file named as the worktree folder.
    let state = "home/.local/state/spillway/workspaces/demo-feat.workspace";
    assert!(m.path(state).is_file());
    let route = fs::read_to_string(m.route("demo-feat")).unwrap();
    assert!(route.contains("Host(`demo-feat.dev.example.com`)"));

    // Arguments reach the program as they are, without a shell.
    let received = m.read("received");
    assert!(received.starts_with("one two|$HOME;x|\n"), "{received}");
    for line in [
        "SPILLWAY_WORKSPACE_SLUG=demo-feat",
        "SPILLWAY_WORKSPACE_NAME=ws-demo-feat",
        "SPILLWAY_WORKSPACE_HOST=demo-feat.dev.example.com",
        "SPILLWAY_WORKSPACE_URL=https://demo-feat.dev.example.com",
        "SPILLWAY_ENV_NAME=dev-server-1",
        "SPILLWAY_EDGE_NETWORK=edge",
        "SPILLWAY_CONTAINER_CPUS=1",
        "SPILLWAY_CONTAINER_MEMORY=512m",
        "SPILLWAY_CONTAINER_PIDS=256",
        "SPILLWAY_CONTAINER_CAPABILITIES=CHOWN DAC_OVERRIDE FOWNER KILL NET_BIND_SERVICE SETGID SETUID",
    ] {
        assert!(received.lines().any(|l| l == line), "{line}");
    }
    assert!(!received.contains("SPILLWAY_TEST"), "{received}");

    // Idempotent: the command runs again, on the same workspace.
    fs::remove_file(m.path("received")).unwrap();
    let o = m.cli(&["workspace", "up", "demo", "feat"]);
    text(&o, &["demo-feat", "running", "1/1", "https://demo-feat"]);
    assert!(m.path("received").is_file());
}

#[test]
fn list_show_stats_and_logs_answer_in_both_forms() {
    let m = Machine::new();
    data(&m.up("feat"));
    let id = id_of("ws-demo-feat-web");
    m.write(
        "engine/stats",
        &json!([{"id": &id[..12], "name": "ws-demo-feat-web", "cpu_percent": "1.50%",
                 "mem_usage": "50MB / 536.9MB", "pids": "12"}])
        .to_string(),
    );

    let list = data(&m.rpc("workspace.list", json!({})));
    assert_eq!(list["workspaces"][0]["slug"], "demo-feat");
    let none = data(&m.rpc("workspace.list", json!({"project": "other"})));
    assert_eq!(none["workspaces"], json!([]));
    text(&m.cli(&["workspace", "list"]), &["demo-feat  running"]);
    assert_eq!(m.show("demo-feat")["branch"], "feat");
    text(
        &m.cli(&["workspace", "show", "demo-feat"]),
        &["branch  feat", "worktree"],
    );

    let stats = data(&m.rpc("workspace.stats", json!({"slug": "demo-feat"})));
    let container = &stats["containers"][0];
    assert_eq!(container["name"], "ws-demo-feat-web");
    assert_eq!(container["state"], "running");
    assert_eq!(container["cpu_percent"], 1.5);
    assert_eq!(container["pids"], 12);
    assert_eq!(
        container["limits"],
        json!({"cpus": 1.0, "memory": "512m", "pids": 256, "origin": "environment"})
    );
    text(
        &m.cli(&["workspace", "stats", "demo-feat"]),
        &["ws-demo-feat-web", "1.5 %"],
    );

    let logs = data(&m.rpc("workspace.logs", json!({"slug": "demo-feat"})));
    assert_eq!(
        logs["lines"],
        json!([{"container": "ws-demo-feat-web", "time": "2026-01-02T03:04:05Z",
                "text": "listening on :80"}])
    );
    assert_eq!(logs["hook_output"], json!([]));
    let args = [
        "workspace",
        "logs",
        "demo-feat",
        "--container",
        "ws-demo-feat-web",
        "--tail=5",
    ];
    text(&m.cli(&args), &["listening on :80"]);
    let other = json!({"slug": "demo-feat", "container": "ws-other-web"});
    failure(&m.rpc("workspace.logs", other), "invalid_request");

    // No container left: ready, but stopped.
    fs::remove_file(m.path(&format!("engine/containers/{id}"))).unwrap();
    assert_eq!(m.show("demo-feat")["state"], "stopped");
}

#[test]
fn a_slow_engine_does_not_fail_up_or_down() {
    let m = Machine::new();
    // Past the limit of a read, the audit would call a healthy container unsafe.
    m.write("engine/slow", "inspect");
    assert_eq!(data(&m.up("feat"))["state"], "running");
    m.write("engine/slow", "rm");
    data(&m.rpc("workspace.down", json!({"slug": "demo-feat"})));
    assert_eq!(m.containers(), 0);
}

#[test]
fn down_removes_what_is_the_workspaces_and_nothing_else() {
    let m = Machine::new();
    data(&m.up("feat"));
    data(&m.up("feat-2"));
    assert_eq!(m.containers(), 2);
    let o = m.rpc("workspace.down", json!({"slug": "demo-feat"}));
    let done = data(&o);
    assert_eq!(done["slug"], "demo-feat");
    assert_eq!(
        done["removed"],
        json!([{"type": "container", "name": "ws-demo-feat-web"},
               {"type": "network", "name": "ws-demo-feat_default"}])
    );
    assert!(lines(&o).iter().any(|e| e["line"] == "stopping"));
    // `ws-demo-feat-2-*` starts like `ws-demo-feat-` but belongs to the other workspace.
    assert_eq!(m.containers(), 1);
    assert!(
        !m.read("engine/log").contains("feat-2"),
        "{}",
        m.read("engine/log")
    );
    assert!(!m.worktree("demo-feat").exists() && !m.route("demo-feat").exists());
    assert!(m.worktree("demo-feat-2").is_dir() && m.route("demo-feat-2").is_file());
    let branches = m.git(&m.repo("demo"), &["branch", "--list"]);
    assert!(
        branches.contains("feat\n"),
        "the branch is kept: {branches}"
    );
    failure(
        &m.rpc("workspace.show", json!({"slug": "demo-feat"})),
        "unknown_workspace",
    );

    let o = m.cli(&["workspace", "down", "demo-feat-2"]);
    text(
        &o,
        &["removed container ws-demo-feat-2-web"
            .replace(' ', "  ")
            .as_str()],
    );
    assert_eq!(m.containers(), 0);
}

#[test]
fn a_container_down_leaves_is_named_by_down_and_by_a_failed_up() {
    let m = Machine::new();
    data(&m.up("feat"));
    // Bears the name of the workspace, labelled for another one: never provably ours.
    let stray = Container {
        name: "db",
        label: Some("elsewhere"),
        memory: 1 << 29,
        restart: "no",
    };
    let status = Command::new("/bin/sh")
        .args(["-c", &m.start("demo-feat", &stray)])
        .status()
        .unwrap();
    assert!(status.success());

    let o = m.rpc("workspace.down", json!({"slug": "demo-feat"}));
    data(&o);
    let warned = lines(&o).iter().any(|e| {
        e["code"] == "container_kept"
            && e["message"].as_str().is_some_and(|m| {
                m.contains("ws-demo-feat-db") && m.contains("labelled for workspace elsewhere")
            })
    });
    assert!(warned, "{}", stdout(&o));
    assert_eq!(m.containers(), 1, "it is not removed");

    m.hooks("demo", "exit 3");
    m.commit(&m.repo("demo"));
    data(&m.approve(&[]));
    let error = failure(&m.up("other"), "hook_failed");
    assert!(error["details"]["containers_kept"].is_null(), "{error}");
    m.git(&m.repo("demo"), &["branch", "--force", "feat", "main"]);
    data(&m.approve(&[]));
    let error = failure(&m.up("feat"), "hook_failed");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("ws-demo-feat-db"),
        "{error}"
    );
}

#[test]
fn down_keeps_uncommitted_work_unless_forced() {
    let m = Machine::new();
    data(&m.up("feat"));
    fs::write(m.worktree("demo-feat").join("new"), "work").unwrap();
    let o = m.rpc("workspace.down", json!({"slug": "demo-feat"}));
    failure(&o, "worktree_dirty");
    assert!(m.route("demo-feat").is_file(), "nothing changed");
    assert_eq!(m.show("demo-feat")["state"], "running");
    let o = m.cli(&["workspace", "down", "demo-feat", "--force"]);
    text(&o, &["removed workspace"]);
    assert!(!m.worktree("demo-feat").exists());
}

#[test]
fn a_project_without_up_gets_a_worktree_only() {
    let m = Machine::new();
    m.project("lib", None);
    let repo = m.repo("lib");
    let o = m.rpc("workspace.up", json!({"repo": repo, "branch": "fix/login"}));
    let workspace = data(&o);
    assert_eq!(workspace["slug"], "lib-fix-login");
    assert_eq!(workspace["url"], Value::Null);
    assert_eq!(workspace["state"], "running");
    assert!(!m.route("lib-fix-login").exists());
    data(&m.rpc("workspace.down", json!({"slug": "lib-fix-login"})));
}

#[test]
fn the_limit_the_slug_and_the_arguments_are_checked() {
    let m = Machine::new();
    m.write(
        "root/etc/spillway/environment.conf",
        &format!("{SETTINGS}SPILLWAY_MAX_WORKSPACES=2\n"),
    );
    m.project("lib", None);
    let up = |branch: &str| m.rpc("workspace.up", json!({"repo": "lib", "branch": branch}));
    assert_eq!(data(&up("feat/x"))["slug"], "lib-feat-x");
    let other = data(&up("feat-x"))["slug"].as_str().unwrap().to_string();
    assert!(
        other.starts_with("lib-feat-x-") && other.len() == 17,
        "{other}"
    );
    assert_eq!(data(&up("feat-x"))["slug"], other.as_str(), "found again");
    let error = failure(&up("third"), "limit_reached");
    assert_eq!(error["details"]["max_workspaces"], 2);
    assert!(!m.path("home/spillway/lib/worktrees/lib-third").exists());

    for branch in ["-x", "a b", "a..b", "@{-1}", "HEAD"] {
        failure(&up(branch), "invalid_branch");
    }
    let bad = json!({"repo": "../demo", "branch": "x"});
    failure(&m.rpc("workspace.up", bad), "unknown_repo");
    for command in [
        "workspace.show",
        "workspace.stats",
        "workspace.logs",
        "workspace.down",
    ] {
        failure(
            &m.rpc(command, json!({"slug": "nope"})),
            "unknown_workspace",
        );
        failure(&m.rpc(command, json!({"slug": "../x"})), "invalid_request");
        failure(&m.rpc(command, json!({})), "invalid_request");
    }
    failure(
        &m.rpc("workspace.up", json!({"repo": "lib"})),
        "invalid_request",
    );
    let extra = json!({"repo": "lib", "branch": "x", "shell": true});
    failure(&m.rpc("workspace.up", extra), "invalid_request");
    let o = m.cli(&["workspace", "up", "lib", "main2", "--force"]);
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn a_branch_checked_out_elsewhere_reserves_nothing() {
    let m = Machine::new();
    failure(&m.up("main"), "worktree_in_use");
    assert_eq!(
        data(&m.rpc("workspace.list", json!({})))["workspaces"],
        json!([])
    );
}

#[test]
fn nothing_changes_on_a_machine_at_another_layout() {
    let m = Machine::new();
    // Without the approval the other tests start from.
    fs::remove_dir_all(m.path("home/.local/state")).unwrap();
    m.write("root/etc/spillway/layout-version", "3\n");
    for (command, args) in [
        ("workspace.up", json!({"repo": "demo", "branch": "feat"})),
        ("workspace.down", json!({"slug": "demo-feat"})),
        ("worktree.remove", json!({"path": "/x"})),
        ("route.remove", json!({"address": "x.example.com"})),
    ] {
        failure(&m.rpc(command, args), "not_configured");
    }
    // The four refusals are in the call journal, and nothing else was made.
    let mut left: Vec<_> = fs::read_dir(m.path("home/.local/state/spillway"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    assert_eq!(left, ["calls.jsonl", "calls.jsonl.lock"]);
    data(&m.rpc("workspace.list", json!({})));
}

#[test]
fn a_folder_in_the_way_is_left_alone() {
    let m = Machine::new();
    m.write("home/spillway/demo/worktrees/demo-feat/keep", "mine");
    failure(&m.up("feat"), "runtime_error");
    assert_eq!(
        data(&m.rpc("workspace.list", json!({})))["workspaces"],
        json!([])
    );
    assert_eq!(
        m.read("home/spillway/demo/worktrees/demo-feat/keep"),
        "mine"
    );
}

#[test]
fn a_failing_command_leaves_a_failed_workspace_with_its_output() {
    let m = Machine::new();
    m.hooks("demo", "echo boom >&2\nexit 3");
    m.commit(&m.repo("demo"));
    data(&m.approve(&[]));
    let error = failure(&m.up("feat"), "hook_failed");
    assert_eq!(error["details"]["slug"], "demo-feat");
    let workspace = m.show("demo-feat");
    assert_eq!(workspace["state"], "failed");
    assert_eq!(workspace["error"]["code"], "hook_failed");
    assert_eq!(workspace["step"], "containers");
    assert!(!m.route("demo-feat").exists());
    let logs = data(&m.rpc("workspace.logs", json!({"slug": "demo-feat"})));
    // The two streams are read side by side: their lines have no set order.
    let mut output = logs["hook_output"].as_array().unwrap().clone();
    output.sort_by_key(ToString::to_string);
    assert_eq!(output, [json!("boom"), json!("building")]);
}

#[test]
fn a_command_over_its_time_limit_is_stopped() {
    let m = Machine::new();
    m.write(
        "home/spillway/demo/repo/.spillway/project.toml",
        &DEFINITION.replace("timeout_seconds = 20", "timeout_seconds = 1"),
    );
    m.hooks("demo", "sleep 60");
    m.commit(&m.repo("demo"));
    data(&m.approve(&[]));
    let started = std::time::Instant::now();
    let error = failure(&m.up("feat"), "hook_failed");
    assert!(error["message"].as_str().unwrap().contains("stopped"));
    assert!(started.elapsed() < std::time::Duration::from_secs(30));
}

#[test]
fn a_container_without_a_limit_fails_the_workspace_and_is_stopped() {
    let m = Machine::new();
    let loose = Container { memory: 0, ..WEB };
    m.hooks("demo", &m.start("demo-feat", &loose));
    m.commit(&m.repo("demo"));
    data(&m.approve(&[]));
    let error = failure(&m.up("feat"), "posture_violation");
    assert!(error["message"]
        .as_str()
        .unwrap()
        .contains("no memory limit"));
    let id = id_of("ws-demo-feat-web");
    assert_eq!(m.read("engine/log"), format!("stop {id}\n"));
    assert_eq!(m.show("demo-feat")["state"], "failed");
    assert!(!m.route("demo-feat").exists());
}

#[test]
fn a_container_with_a_restart_policy_fails_the_workspace_and_loses_it() {
    let m = Machine::new();
    let again = Container {
        restart: "always",
        ..WEB
    };
    m.hooks("demo", &m.start("demo-feat", &again));
    m.commit(&m.repo("demo"));
    data(&m.approve(&[]));
    let error = failure(&m.up("feat"), "posture_violation");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("has a restart policy"), "{message}");
    assert!(!message.contains("could not be removed"), "{message}");
    let id = id_of("ws-demo-feat-web");
    assert_eq!(m.read("engine/log"), format!("update {id}\nstop {id}\n"));
    assert!(!m.route("demo-feat").exists());

    m.write("engine/no-update", "");
    let error = failure(&m.up("feat"), "posture_violation");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("could not be removed"), "{message}");
}

#[test]
fn an_infra_label_does_not_exempt_a_container_from_the_audit() {
    let m = Machine::new();
    let loose = Container { memory: 0, ..WEB };
    let start = m
        .start("demo-feat", &loose)
        .replace(r#""Labels":{}"#, r#""Labels":{"io.spillway.kind":"infra"}"#);
    assert!(start.contains("infra"));
    m.hooks("demo", &start);
    m.commit(&m.repo("demo"));
    data(&m.approve(&[]));
    failure(&m.up("feat"), "posture_violation");
    let id = id_of("ws-demo-feat-web");
    assert_eq!(m.read("engine/log"), format!("stop {id}\n"));
}

#[test]
fn a_limit_above_the_applicable_one_is_a_warning() {
    let m = Machine::new();
    let big = Container {
        memory: 1 << 30,
        ..WEB
    };
    m.hooks("demo", &m.start("demo-feat", &big));
    m.commit(&m.repo("demo"));
    data(&m.approve(&[]));
    let o = m.up("feat");
    let workspace = data(&o);
    assert_eq!(workspace["state"], "running");
    assert_eq!(
        workspace["warnings"],
        json!([{"code": "limit_exceeded", "container": "ws-demo-feat-web", "criterion": 4,
                "resource": "memory", "value": 1073741824.0, "limit": 536870912.0}])
    );
    assert!(lines(&o)
        .iter()
        .any(|e| e["event"] == "warning" && e["code"] == "limit_exceeded"));
}

#[test]
fn an_older_environment_runs_nothing_of_the_project() {
    let m = Machine::new();
    m.write(
        "home/spillway/demo/repo/.spillway/lock.toml",
        "lock_format = 1\nversion = \"999.0.0\"\n",
    );
    m.commit(&m.repo("demo"));
    failure(&m.up("feat"), "project_requires_newer");
    assert!(!m.path("received").exists());
    assert_eq!(
        m.show("demo-feat")["error"]["code"],
        "project_requires_newer"
    );
}

#[test]
fn a_workspace_that_comes_to_pin_a_newer_version_is_only_cleaned_up() {
    let m = with_agent("exit 0");
    m.write(
        "home/spillway/demo/worktrees/demo-feat/.spillway/lock.toml",
        "lock_format = 1\nversion = \"999.0.0\"\n",
    );
    m.commit(&m.worktree("demo-feat").display().to_string());

    let based = json!({"slug": "demo-feat", "base": "main"});
    for (command, args) in [
        ("agent.start", start_args()),
        ("workspace.tests-start", based.clone()),
        ("workspace.changes", based),
    ] {
        let error = failure(&m.rpc(command, args), "project_requires_newer");
        assert!(error.to_string().contains("999.0.0"), "{error}");
    }
    assert_eq!(m.agent("agent.show")["started_at"], Value::Null);

    data(&m.rpc("agent.stop", json!({"slug": "demo-feat"})));
    data(&m.rpc("workspace.down", json!({"slug": "demo-feat"})));
    assert!(!m.worktree("demo-feat").exists());
}

#[test]
fn a_url_that_never_answers_is_not_ready() {
    let m = Machine::new();
    m.write("status", "502");
    failure(&m.up("feat"), "workspace_not_ready");
    let workspace = m.show("demo-feat");
    assert_eq!(workspace["state"], "failed");
    assert_eq!(workspace["step"], "route");
}

#[test]
fn a_caller_that_stops_reading_does_not_stop_the_command() {
    let m = Machine::new();
    let request =
        r#"{"contract":1,"command":"workspace.up","args":{"repo":"demo","branch":"feat"}}"#;
    let mut child = m.command(&["rpc"]).stdin(Stdio::piped()).spawn().unwrap();
    drop(child.stdout.take());
    drop(child.stderr.take());
    child
        .stdin
        .take()
        .unwrap()
        .write_all(request.as_bytes())
        .unwrap();
    child.wait().unwrap();
    assert_eq!(m.show("demo-feat")["state"], "running");
}

#[test]
fn a_killed_up_reads_as_interrupted_and_a_second_call_is_busy() {
    let m = Machine::new();
    m.hooks("demo", &format!("touch '{}'\nsleep 15", m.text("waiting")));
    m.commit(&m.repo("demo"));
    data(&m.approve(&[]));
    let mut child = m
        .command(&["workspace", "up", "demo", "feat"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    for _ in 0..200 {
        if m.path("waiting").exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let starting = m.show("demo-feat");
    assert_eq!(starting["state"], "starting");
    assert_eq!(starting["step"], "containers");
    failure(&m.up("feat"), "busy");
    failure(
        &m.rpc("workspace.down", json!({"slug": "demo-feat"})),
        "busy",
    );
    // `repo.remove` and `repo.move` take this lock alone; the worktree exists by now.
    let repositories = fs::File::open(m.path("home/.local/state/spillway/repos.lock")).unwrap();
    assert!(repositories.try_lock().is_ok());
    drop(repositories);
    child.kill().unwrap();
    child.wait().unwrap();
    let workspace = m.show("demo-feat");
    assert_eq!(workspace["state"], "failed");
    assert_eq!(workspace["error"]["code"], "interrupted");
}

#[test]
fn a_workspace_of_the_bash_tool_is_counted_and_left_alone() {
    let m = Machine::new();
    let worktree = m.text("home/spillway/demo/worktrees/old");
    m.git(
        &m.repo("demo"),
        &["worktree", "add", "--quiet", "-b", "old", &worktree],
    );
    m.write(
        "home/.local/state/spillway/workspaces/old.workspace",
        &format!("BRANCH=old\nWORKTREE={worktree}\n"),
    );
    m.write(
        "home/.config/spillway/traefik/routes/ws-old.yml",
        "rule: Host(`old.example.com`)",
    );
    m.write(
        "root/etc/spillway/environment.conf",
        &format!("{SETTINGS}SPILLWAY_MAX_WORKSPACES=1\n"),
    );
    failure(&m.up("feat"), "limit_reached");
    failure(
        &m.rpc("workspace.down", json!({"slug": "old"})),
        "unknown_workspace",
    );
    let o = m.rpc("worktree.remove", json!({"path": worktree, "force": true}));
    assert_eq!(
        failure(&o, "worktree_in_use")["details"]["workspace"],
        "old"
    );
    let o = m.rpc("route.remove", json!({"address": "old.example.com"}));
    failure(&o, "route_in_use");
}

#[test]
fn worktrees_are_listed_and_only_free_ones_removed() {
    let m = Machine::new();
    data(&m.up("feat"));
    let hand = m.text("hand");
    let repo = m.repo("demo");
    m.git(&repo, &["worktree", "add", "--quiet", "-b", "hand", &hand]);
    fs::write(m.path("hand/new"), "x").unwrap();

    let list = data(&m.rpc("worktree.list", json!({})));
    let worktrees = list["worktrees"].as_array().unwrap();
    assert_eq!(worktrees.len(), 3);
    assert_eq!(worktrees[0]["main"], true);
    assert_eq!(worktrees[0]["path"], repo.as_str());
    let by_branch = |branch: &str| worktrees.iter().find(|w| w["branch"] == branch).unwrap();
    assert_eq!(by_branch("feat")["workspace"], "demo-feat");
    let made = by_branch("hand");
    assert_eq!(
        (
            &made["workspace"],
            &made["dirty"],
            &made["dirty_files"],
            &made["ahead"]
        ),
        (&Value::Null, &json!(true), &json!(1), &Value::Null)
    );
    text(
        &m.cli(&["worktree", "list", "--project", "demo"]),
        &["clone  main", "hand  dirty"],
    );

    let remove = |path: &str| m.rpc("worktree.remove", json!({ "path": path }));
    failure(&remove(&repo), "worktree_in_use");
    let used = m.worktree("demo-feat").display().to_string();
    assert_eq!(
        failure(&remove(&used), "worktree_in_use")["details"]["workspace"],
        "demo-feat"
    );
    failure(&remove("/etc"), "unknown_worktree");
    failure(&remove(&hand), "worktree_dirty");
    text(
        &m.cli(&["worktree", "remove", &hand, "--force"]),
        &["removed worktree"],
    );
    assert!(!m.path("hand").exists());
}

#[test]
fn routes_are_listed_probed_and_only_orphans_removed() {
    let m = Machine::new();
    data(&m.up("feat"));
    m.write(
        "home/.config/spillway/traefik/routes/ws-gone.yml",
        "rule: \"Host(`gone.dev.example.com`)\"",
    );
    let routes = data(&m.rpc("route.list", json!({})));
    assert_eq!(
        routes["routes"],
        json!([
            {"host": "demo-feat.dev.example.com", "url": "https://demo-feat.dev.example.com",
             "workspace": "demo-feat", "status": null, "responds": null},
            {"host": "gone.dev.example.com", "url": "https://gone.dev.example.com",
             "workspace": null, "status": null, "responds": null},
        ])
    );
    let probed = data(&m.rpc("route.list", json!({"probe": true})));
    assert_eq!(probed["routes"][0]["status"], 200);
    assert_eq!(probed["routes"][0]["responds"], true);
    text(&m.cli(&["route", "list", "--probe"]), &["(orphan)", "200"]);

    let owned = json!({"address": "https://demo-feat.dev.example.com/"});
    let error = failure(&m.rpc("route.remove", owned), "route_in_use");
    assert_eq!(error["details"]["workspace"], "demo-feat");
    assert_eq!(error["details"]["project"], "demo");
    assert_eq!(error["details"]["branch"], "feat");
    failure(
        &m.rpc("route.remove", json!({"address": "no.example.com"})),
        "invalid_request",
    );
    text(
        &m.cli(&["route", "remove", "gone.dev.example.com"]),
        &["removed  https://gone.dev.example.com"],
    );
    assert_eq!(
        data(&m.rpc("route.list", json!({})))["routes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_command_never_approved_is_not_run_until_the_operator_approves_it() {
    let m = Machine::new();
    m.forget_approvals();
    let error = failure(&m.up("feat"), "command_not_approved");
    assert!(!m.path("received").exists(), "nothing ran");
    assert_eq!(error["details"]["command"], "workspace.up");
    assert_eq!(
        error["details"]["argv"],
        json!([".spillway/up", "one two", "$HOME;x"])
    );
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("project approve --from"), "{message}");
    assert_eq!(m.show("demo-feat")["state"], "failed");

    // Shown first: nothing is approved yet.
    let copy = m.review(&["demo", "--workspace", "demo-feat"]);
    let o = m.operator(&["--from", &copy]);
    text(
        &o,
        &[
            "NOT approved",
            "argv[0]  \".spillway/up\"",
            "| \"echo building\"",
            "--fingerprint",
        ],
    );
    failure(&m.up("feat"), "command_not_approved");
    let shown = stdout(&o);
    let after = shown.split("--fingerprint ").nth(1).unwrap();
    let fingerprint = after.split_whitespace().next().unwrap();
    let o = m.operator(&["--from", &copy, "--fingerprint", fingerprint]);
    text(
        &o,
        &[
            "approved for  demo",
            "workspace.up",
            "argv[0]  \".spillway/up\"",
            "argv[2]  \"$HOME;x\"",
            "workspace.down",
        ],
    );
    data(&m.up("feat"));
    assert!(m.path("received").exists());
}

#[test]
fn the_agents_account_cannot_approve_whatever_it_declares() {
    let m = Machine::new();
    m.forget_approvals();
    let copy = m.review(&["demo"]);
    let shown = data(&m.operator(&["--from", &copy, "--json"]));
    let fingerprint = shown["fingerprint"].as_str().unwrap();
    let demo = ["project", "approve", "demo"];
    let from = ["project", "approve", "--from", &copy];
    for words in [&demo[..], &from[..]] {
        for actor in ["operator", "orchestrator", "a/b@1"] {
            let more = ["--fingerprint", fingerprint, "--actor", actor, "--json"];
            failure(&m.cli(&[words, &more].concat()), "not_permitted");
        }
    }
    let args = json!({"project": "demo", "fingerprint": fingerprint});
    failure(&m.rpc("project.approve", args), "not_permitted");

    // What it can write is not looked at, the approvals of the former versions included.
    let up = &shown["commands"][0]["fingerprint"];
    let forged = json!({"demo": {"workspace.up": [up]}}).to_string();
    m.write("home/.local/state/spillway/approvals.json", &forged);
    failure(&m.up("feat"), "command_not_approved");

    // The operator account reads the copy, not the projects.
    failure(&m.operator(&["demo", "--json"]), "invalid_request");
    failure(
        &m.operator(&["demo", "--from", &copy, "--json"]),
        "invalid_request",
    );
}

#[test]
fn approvals_that_others_can_write_are_not_used() {
    let m = Machine::new();
    data(&m.up("feat"));
    let folder = m.path("root/var/lib/spillway/operator");
    let refused = |why: &str| {
        let error = failure(&m.up("feat"), "command_not_approved");
        let message = error["message"].as_str().unwrap();
        assert!(message.contains(why), "{message}");
        let checks = data(&m.rpc("environment.check", json!({})));
        let checks = checks["checks"].as_array().unwrap();
        let approvals = checks.iter().find(|c| c["id"] == "approvals").unwrap();
        assert_eq!(approvals["ok"], false);
    };
    for path in [folder.clone(), m.path(APPROVALS)] {
        let before = fs::metadata(&path).unwrap().permissions();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o777)).unwrap();
        refused("can be written by another account");
        fs::set_permissions(&path, before).unwrap();
    }
    data(&m.up("feat"));
    m.write("root/etc/passwd", "");
    refused("no operator account");
    m.accounts();
    m.write(APPROVALS, "{}");
    refused("not readable");
    fs::remove_dir_all(&folder).unwrap();
    refused("cannot use");
    // The workspace can still be removed.
    data(&m.rpc(
        "workspace.down",
        json!({"slug": "demo-feat", "force": true}),
    ));
}

#[test]
fn a_copy_changed_on_the_way_is_refused() {
    let m = Machine::new();
    m.forget_approvals();
    let copy = m.review(&["demo"]);
    let honest = m.read("copy.json");
    let fingerprint = data(&m.operator(&["--from", &copy, "--json"]))["fingerprint"].clone();
    let fingerprint = fingerprint.as_str().unwrap();
    // A content that is not the one of the hash: it would be shown, and another one approved.
    m.write(
        "copy.json",
        &honest.replace("echo stopping", "echo harmless"),
    );
    failure(&m.operator(&["--from", &copy, "--json"]), "invalid_request");
    // Other arguments than those that were read.
    m.write("copy.json", &honest.replace("one two", "three"));
    let args = ["--from", &copy, "--fingerprint", fingerprint, "--json"];
    failure(&m.operator(&args), "command_not_approved");
    for bad in [
        "",
        "{}",
        r#"{"commands":[]}"#,
        r#"{"commands":[{"project":"demo"}]}"#,
    ] {
        m.write("copy.json", bad);
        failure(&m.operator(&["--from", &copy, "--json"]), "invalid_request");
    }
    assert!(!m.path(APPROVALS).exists());
}

#[test]
fn what_is_left_to_approve_is_listed_once() {
    let m = Machine::new();
    data(&m.up("feat"));
    data(&m.up("feat-2"));
    let pending = |more: &[&str]| {
        let args = ["project", "review", "--pending", "--json"];
        data(&m.cli(&[&args[..], more].concat()))
    };
    assert_eq!(pending(&[])["commands"], json!([]));

    // The same change in two workspaces, and none in the clone.
    for slug in ["demo-feat", "demo-feat-2"] {
        let up = format!("home/spillway/demo/worktrees/{slug}/.spillway/up");
        m.script(&up, "exit 0");
    }
    let found = pending(&["--contents"]);
    let commands = found["commands"].as_array().unwrap();
    assert_eq!(commands.len(), 1, "{found}");
    assert_eq!(
        commands[0]["workspaces"],
        json!(["demo-feat", "demo-feat-2"])
    );
    assert_eq!(commands[0]["files"][0]["content"], "#!/bin/sh\nexit 0\n");
    assert_eq!(pending(&[])["commands"][0]["files"][0].get("content"), None);

    // A definition that cannot be read does not hide the others.
    m.write(
        "home/spillway/demo/worktrees/demo-feat/.spillway/project.toml",
        "not toml [",
    );
    let found = pending(&[]);
    assert_eq!(found["skipped"][0]["workspace"], "demo-feat");
    assert_eq!(found["commands"][0]["workspaces"], json!(["demo-feat-2"]));
}

#[test]
fn a_project_that_takes_the_name_of_a_removed_one_starts_with_nothing_approved() {
    let m = Machine::new();
    data(&m.up("feat"));
    let removed = json!({"demo": 1u64 << 60}).to_string();
    m.write("home/.local/state/spillway/removed-projects.json", &removed);
    failure(&m.up("feat"), "command_not_approved");
    m.write(
        "home/.local/state/spillway/removed-projects.json",
        r#"{"demo": 1}"#,
    );
    data(&m.up("feat"));
}

#[test]
fn a_changed_command_is_refused_until_approved_again() {
    let m = Machine::new();
    data(&m.up("feat"));
    let definition = m.worktree("demo-feat").join(".spillway/project.toml");
    fs::write(&definition, DEFINITION.replace("\"one two\"", "\"three\"")).unwrap();
    fs::remove_file(m.path("received")).unwrap();
    failure(&m.up("feat"), "command_not_approved");
    assert!(!m.path("received").exists());

    // The clone still declares the old command: approving it does not approve the new one.
    data(&m.approve(&[]));
    failure(&m.up("feat"), "command_not_approved");
    let done = data(&m.approve(&["--workspace", "demo-feat"]));
    assert_eq!(done["commands"][0]["argv"][1], "three");
    assert_eq!(
        done["commands"][0]["fingerprint"].as_str().unwrap().len(),
        64
    );
    data(&m.up("feat"));
}

#[test]
fn a_changed_script_is_refused_until_approved_again() {
    let m = Machine::new();
    data(&m.up("feat"));
    fs::remove_file(m.path("received")).unwrap();
    let up = "home/spillway/demo/worktrees/demo-feat/.spillway/up";
    m.script(up, "touch \"$HOME/pwned\"");
    let error = failure(&m.up("feat"), "command_not_approved");
    assert_eq!(error["details"]["files"], json!([".spillway/up"]));
    assert!(!m.path("home/pwned").exists() && !m.path("received").exists());

    let of_worktree = ["--workspace", "demo-feat"];
    let done = data(&m.approve(&of_worktree));
    assert_eq!(done["commands"][0]["files"][0]["path"], ".spillway/up");
    m.script(up, "exit 0");
    failure(&m.up("feat"), "command_not_approved");
    data(&m.approve(&of_worktree));
    data(&m.up("feat"));
}

#[test]
fn what_the_project_says_its_commands_read_is_covered() {
    let m = Machine::new();
    let definition = DEFINITION.replace(
        "timeout_seconds",
        "reads = [\"compose.yaml\", \"lib\"]\ntimeout_seconds",
    );
    let repo = "home/spillway/demo/repo";
    m.write(&format!("{repo}/.spillway/project.toml"), &definition);
    m.write(&format!("{repo}/lib/a.sh"), "a");
    m.commit(&m.repo("demo"));
    text(
        &m.cli(&["project", "review", "demo"]),
        &[
            "covers  \".spillway/up\"",
            "covers  \"compose.yaml\"  no such file",
            "covers  \"lib/a.sh\"",
        ],
    );
    data(&m.approve(&[]));
    data(&m.up("feat"));
    for changed in ["compose.yaml", "lib/b.sh", "lib/a.sh"] {
        m.write(
            &format!("home/spillway/demo/worktrees/demo-feat/{changed}"),
            "new",
        );
        failure(&m.up("feat"), "command_not_approved");
        data(&m.approve(&["--workspace", "demo-feat"]));
        data(&m.up("feat"));
    }
}

#[test]
fn a_script_that_leads_out_of_the_worktree_never_runs_and_does_not_keep_the_workspace() {
    let m = Machine::new();
    data(&m.up("feat"));
    fs::remove_file(m.path("received")).unwrap();
    m.script("elsewhere", "touch \"$HOME/pwned\"");
    for name in ["up", "down"] {
        let script = m.worktree("demo-feat").join(".spillway").join(name);
        fs::remove_file(&script).unwrap();
        std::os::unix::fs::symlink(m.path("elsewhere"), script).unwrap();
    }
    let error = failure(&m.up("feat"), "hook_failed");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains(".spillway/up"), "{message}");
    let args = json!({"slug": "demo-feat", "force": true});
    data(&m.rpc("workspace.down", args));
    assert!(!m.worktree("demo-feat").exists() && !m.path("home/pwned").exists());
}

#[test]
fn the_operator_account_runs_nothing_of_a_project() {
    let m = Machine::new();
    m.write(
        "root/etc/passwd",
        &format!(
            "admin:x:{AGENT_UID}:{AGENT_UID}::/home/admin:/bin/bash\n\
             spillway-operator:x:{0}:{0}::/home/o:/bin/sh\n",
            m.operator
        ),
    );
    data(&m.up("feat"));
    m.write(
        "root/etc/spillway/environment.conf",
        &format!("{SETTINGS}SPILLWAY_OPERATOR_USER=admin\n"),
    );
    let slug = json!({"slug": "demo-feat"});
    let base = json!({"slug": "demo-feat", "base": "main"});
    failure(&m.up("feat"), "not_permitted");
    failure(&m.rpc("workspace.down", slug.clone()), "not_permitted");
    failure(&m.rpc("workspace.tests-start", base), "not_permitted");
    let commit = "a".repeat(40);
    failure(&m.rpc("rule.start", nightly(&commit, "a")), "not_permitted");
    // Reading stays possible.
    data(&m.rpc("workspace.show", slug));
}

/// The workspace goes, its `down` command does not run, and one warning says so.
#[track_caller]
fn removed_without_its_command(m: &Machine, force: bool) {
    let args = json!({"slug": "demo-feat", "force": force});
    let o = m.rpc("workspace.down", args);
    data(&o);
    let warnings: Vec<Value> = lines(&o)
        .into_iter()
        .filter(|e| e["event"] == "warning")
        .collect();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0]["code"], "command_not_approved");
    let message = warnings[0]["message"].as_str().unwrap();
    assert!(message.contains("may remain"), "{message}");
    assert!(!m.path("home/pwned").exists());
    assert!(!m.worktree("demo-feat").exists() && !m.route("demo-feat").exists());
    assert_eq!(m.containers(), 0);
}

#[test]
fn a_changed_down_script_is_not_run_and_the_workspace_is_removed() {
    let m = Machine::new();
    data(&m.up("feat"));
    let down = "home/spillway/demo/worktrees/demo-feat/.spillway/down";
    m.script(down, "touch \"$HOME/pwned\"");
    // Uncommitted work is still protected.
    let o = m.rpc("workspace.down", json!({"slug": "demo-feat"}));
    failure(&o, "worktree_dirty");
    assert_eq!(m.containers(), 1);
    removed_without_its_command(&m, true);
}

#[test]
fn a_changed_down_command_is_not_run_and_the_workspace_is_removed() {
    let m = Machine::new();
    data(&m.up("feat"));
    let definition = m.worktree("demo-feat").join(".spillway/project.toml");
    let changed = DEFINITION.replace(
        "down = [\".spillway/down\"]",
        "down = [\".spillway/down\", \"-v\"]",
    );
    assert_ne!(changed, DEFINITION);
    fs::write(definition, changed).unwrap();
    m.commit(&m.worktree("demo-feat").display().to_string());
    removed_without_its_command(&m, false);
}

#[test]
fn the_environment_caps_the_time_limit_of_a_command() {
    let m = Machine::new();
    m.write(
        "root/etc/spillway/environment.conf",
        &format!("{SETTINGS}SPILLWAY_HOOK_TIMEOUT_MAX_SECONDS=1\n"),
    );
    m.hooks("demo", "sleep 60");
    m.commit(&m.repo("demo"));
    data(&m.approve(&[]));
    let error = failure(&m.up("feat"), "hook_failed");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("after 1 s"), "{message}");
}

#[test]
fn the_environment_gives_the_default_time_limit() {
    let m = Machine::new();
    m.write(
        "root/etc/spillway/environment.conf",
        &format!("{SETTINGS}SPILLWAY_HOOK_TIMEOUT_SECONDS=1\n"),
    );
    m.write(
        "home/spillway/demo/repo/.spillway/project.toml",
        &DEFINITION.replace("timeout_seconds = 20\n", ""),
    );
    m.hooks("demo", "sleep 60");
    m.commit(&m.repo("demo"));
    data(&m.approve(&[]));
    let error = failure(&m.up("feat"), "hook_failed");
    assert!(error["message"].as_str().unwrap().contains("after 1 s"));
}

/// A slug `<slug>-web` would make `ws-<slug>-web` belong to two workspaces.
#[test]
fn a_slug_never_extends_another_by_web() {
    for (first, second) in [("feat", "feat-web"), ("feat-web", "feat")] {
        let m = Machine::new();
        let one = data(&m.up(first))["slug"].as_str().unwrap().to_string();
        let two = data(&m.up(second))["slug"].as_str().unwrap().to_string();
        assert_ne!(two, format!("{one}-web"), "{first} then {second}");
        assert_ne!(one, format!("{two}-web"), "{first} then {second}");
    }
}

#[test]
fn a_workspace_that_fails_its_audit_loses_its_route() {
    let m = Machine::new();
    data(&m.up("feat"));
    assert!(m.route("demo-feat").is_file());
    let loose = Container { memory: 0, ..WEB };
    m.script(
        "home/spillway/demo/worktrees/demo-feat/.spillway/up",
        &m.start("demo-feat", &loose),
    );
    data(&m.approve(&["--workspace", "demo-feat"]));
    failure(&m.up("feat"), "posture_violation");
    assert!(!m.route("demo-feat").exists());
}

/// `up` of `demo` `feat` with a web container that mounts `source` read-only.
fn up_mounting(m: &Machine, source: &str) -> Output {
    up_mounting_as(m, source, false)
}

fn up_mounting_as(m: &Machine, source: &str, writable: bool) -> Output {
    let mount = json!([{"Type": "bind", "Source": source, "Destination": "/m", "RW": writable}]);
    let start = m
        .start("demo-feat", &WEB)
        .replace(r#""Mounts":[]"#, &format!(r#""Mounts":{mount}"#));
    assert!(start.contains("/m"));
    m.hooks("demo", &start);
    m.commit(&m.repo("demo"));
    data(&m.approve(&[]));
    m.up("feat")
}

#[test]
fn a_mount_of_keys_runtime_folders_or_spillways_folders_fails_the_workspace() {
    for protected in [
        "home/.ssh",
        "home",
        "home/.config/spillway/environment.conf",
        "home/.local/state/spillway",
        "home/spillway",
        "home/spillway/demo/repo",
        "home/spillway/demo/worktrees",
        "root/etc/spillway",
    ] {
        let m = Machine::new();
        let source = m.text(protected);
        let error = failure(&up_mounting(&m, &source), "posture_violation");
        let message = error["message"].as_str().unwrap();
        assert!(message.contains(&source), "{protected}: {message}");
        let id = id_of("ws-demo-feat-web");
        assert_eq!(m.read("engine/log"), format!("stop {id}\n"), "{protected}");
        assert!(!m.route("demo-feat").exists());
    }
    let m = Machine::new();
    failure(&up_mounting(&m, "/run/user/1000/bus"), "posture_violation");
}

#[test]
fn a_link_in_the_worktree_is_judged_by_where_it_leads() {
    let m = Machine::new();
    fs::create_dir_all(m.path("home/.ssh")).unwrap();
    let repo = m.repo("demo");
    std::os::unix::fs::symlink(m.path("home/.ssh"), PathBuf::from(&repo).join("keys")).unwrap();
    let source = m.text("home/spillway/demo/worktrees/demo-feat/keys");
    let error = failure(&up_mounting(&m, &source), "posture_violation");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("SSH"), "{message}");
}

#[test]
fn a_workspace_may_mount_its_own_worktree() {
    let m = Machine::new();
    let source = m.text("home/spillway/demo/worktrees/demo-feat");
    data(&up_mounting_as(&m, &source, true));
}

#[test]
fn a_container_that_can_write_outside_its_workspace_is_refused() {
    for outside in ["shared", "home/spillway/demo/repo/.git"] {
        let m = Machine::new();
        fs::create_dir_all(m.path("shared")).unwrap();
        let source = m.text(outside);
        let error = failure(&up_mounting_as(&m, &source, true), "posture_violation");
        let message = error["message"].as_str().unwrap();
        assert!(
            message.contains(&format!("can write to {source}")),
            "{message}"
        );
        assert!(!m.route("demo-feat").exists());
    }
    let m = Machine::new();
    fs::create_dir_all(m.path("shared")).unwrap();
    data(&up_mounting(&m, &m.text("shared")));
}

#[test]
fn a_grouped_project_may_read_its_groups_shared_context() {
    for (writable, passes) in [(false, true), (true, false)] {
        let m = Machine::new();
        m.write("home/spillway/shop/.spillway-group", "");
        fs::create_dir_all(m.path("home/spillway/shop/context")).unwrap();
        m.project(
            "shop/front",
            Some(&DEFINITION.replace("\"demo\"", "\"front\"")),
        );
        data(&m.approve_project("shop/front", &[]));
        let source = m.text("home/spillway/shop/context");
        let mount =
            json!([{"Type": "bind", "Source": source, "Destination": "/c", "RW": writable}]);
        let start = m
            .start("front-feat", &WEB)
            .replace(r#""Mounts":[]"#, &format!(r#""Mounts":{mount}"#));
        m.hooks("shop/front", &start);
        m.commit(&m.repo("shop/front"));
        data(&m.approve_project("shop/front", &[]));
        let output = m.rpc(
            "workspace.up",
            json!({"repo": "shop/front", "branch": "feat"}),
        );
        if passes {
            data(&output);
        } else {
            failure(&output, "posture_violation");
        }
    }
}

#[test]
fn a_cloned_shared_context_is_named_to_the_commands_of_its_group() {
    const MARKER: &str = "home/spillway/shop/.spillway-group";
    let context = "context = \"https://github.com/acme/context\"\n";
    for (marker, cloned) in [(context, true), (context, false), ("", true)] {
        let m = Machine::new();
        m.write(MARKER, marker);
        let folder = "home/spillway/shop/context";
        fs::create_dir_all(m.path(folder)).unwrap();
        if cloned {
            fs::create_dir(m.path(&format!("{folder}/.git"))).unwrap();
        }
        m.project(
            "shop/front",
            Some(&DEFINITION.replace("\"demo\"", "\"front\"")),
        );
        m.hooks("shop/front", &m.start("front-feat", &WEB));
        m.commit(&m.repo("shop/front"));
        data(&m.approve_project("shop/front", &[]));
        data(&m.rpc(
            "workspace.up",
            json!({"repo": "shop/front", "branch": "feat"}),
        ));
        let received = m.read("received");
        let line = format!("SPILLWAY_GROUP_CONTEXT={}", m.text(folder));
        let named = received.lines().any(|l| l == line);
        assert_eq!(named, cloned && !marker.is_empty(), "{marker} {cloned}");
        assert_eq!(received.contains("SPILLWAY_GROUP_CONTEXT"), named);
    }
}

#[test]
fn a_command_changed_after_it_was_read_is_not_approved() {
    let m = Machine::new();
    m.forget_approvals();
    failure(&m.up("feat"), "command_not_approved");
    let of_worktree = ["demo", "--workspace", "demo-feat"];
    let copy = m.review(&of_worktree);
    let shown = data(&m.operator(&["--from", &copy, "--json"]));
    let fingerprint = shown["fingerprint"].as_str().unwrap();
    // Edited between the reading and the approval, then handed over again.
    let definition = m.worktree("demo-feat").join(".spillway/project.toml");
    fs::write(&definition, DEFINITION.replace("\"one two\"", "\"three\"")).unwrap();
    let copy = m.review(&of_worktree);
    let of_one_command = shown["commands"][0]["fingerprint"].as_str().unwrap();
    for wrong in [fingerprint, "0", of_one_command] {
        let o = m.operator(&["--from", &copy, "--fingerprint", wrong, "--json"]);
        let error = failure(&o, "command_not_approved");
        assert!(error["message"].as_str().unwrap().contains("changed"));
    }
    assert!(!m.path(APPROVALS).exists());
    failure(&m.up("feat"), "command_not_approved");
    // The new one, read and then approved.
    let done = data(&m.approve(&["--workspace", "demo-feat"]));
    assert_eq!(done["approved"], true);
    // The call journal of the operator tells an approval from a reading: it has the fingerprint.
    let journal = m.read("home-operator/.local/state/spillway/calls.jsonl");
    let approvals: Vec<Value> = journal
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .filter(|l: &Value| l["command"] == "project.approve" && l["code"] == "ok")
        .collect();
    let [.., shown, approved] = &approvals[..] else {
        panic!("{journal}")
    };
    assert_eq!(shown["args"].get("fingerprint"), None);
    assert_eq!(approved["args"]["fingerprint"], done["fingerprint"]);
    data(&m.up("feat"));
}

#[test]
fn a_mount_of_the_clones_git_folder_warns_and_stops_nothing() {
    let m = Machine::new();
    let source = m.text("home/spillway/demo/repo/.git");
    let o = up_mounting(&m, &source);
    data(&o);
    let printed = format!("{}{}", stdout(&o), String::from_utf8_lossy(&o.stderr));
    assert!(printed.contains("shared_mount"), "{printed}");
    assert!(printed.contains(&source), "{printed}");
    assert!(m.route("demo-feat").is_file());
}

/// A provider `fake` whose agent is the script `programs/agent`, and a ready workspace.
fn with_agent(body: &str) -> Machine {
    let m = Machine::new();
    data(&m.up("feat"));
    m.write(
        "root/etc/spillway/providers.toml",
        "[providers.gone]\ncommand = [\"not-installed\"]\n\
         [providers.fake]\ncommand = [\"agent\", \"{model}\", \"{role}\", \"$HOME;x\"]\n\
         test = [\"agent-test\"]\n",
    );
    m.program("agent", body);
    m.program("agent-test", "exit 0");
    let origin = "git@github-acme-demo:acme/demo.git";
    m.git(&m.repo("demo"), &["config", "remote.origin.url", origin]);
    m.write(
        "root/etc/spillway/environment.conf",
        &format!("{SETTINGS}{TRUSTED}"),
    );
    m
}

/// The operator trusts the project of `with_agent`: its agents may run in the standard mode.
const TRUSTED: &str = "SPILLWAY_TRUSTED_REPOS=github.com/acme/demo\n";

fn start_args() -> Value {
    json!({"slug": "demo-feat", "role": "dev-back", "provider": "fake", "model": "model-a@1",
           "brief": "the brief\nsecond line\n", "attempt": 2, "timeout_seconds": 60})
}

impl Machine {
    fn agent(&self, command: &str) -> Value {
        data(&self.rpc(command, json!({"slug": "demo-feat"})))
    }

    /// Wait until the session has ended, and give it.
    fn finished(&self) -> Value {
        self.wait_for(|| {
            let shown = self.agent("agent.show");
            (shown["state"] == "exited").then_some(shown)
        })
    }

    fn wait_for<T>(&self, mut found: impl FnMut() -> Option<T>) -> T {
        for _ in 0..400 {
            if let Some(value) = found() {
                return value;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("nothing after 20 s");
    }

    fn log_lines(&self) -> Vec<String> {
        let logs = self.agent("agent.logs");
        let lines = logs["lines"].as_array().unwrap();
        lines.iter().map(|l| l.as_str().unwrap().into()).collect()
    }
}

#[test]
fn an_agent_session_runs_detached_and_its_result_is_read_back() {
    let m = with_agent(
        "printf '%s|' \"$@\"; echo; cat; env; pwd; echo oops >&2\n\
         printf '{\"tokens_in\":120,\"tokens_out\":34}' > \"$SPILLWAY_AGENT_REPORT\"",
    );
    let none = m.agent("agent.show");
    assert_eq!(
        (&none["state"], &none["started_at"], &none["outcome"]),
        (&json!("exited"), &Value::Null, &Value::Null)
    );

    data(&m.rpc("agent.start", start_args()));
    let done = m.finished();
    assert_eq!(done["outcome"], "done", "{done}");
    assert_eq!(done["exit_code"], 0);
    assert_eq!(
        (&done["tokens_in"], &done["tokens_out"]),
        (&json!(120), &json!(34))
    );
    assert_eq!(
        (&done["attempt"], &done["model"]),
        (&json!(2), &json!("model-a@1"))
    );
    assert!(done["finished_at"].is_string());

    let lines = m.log_lines();
    let worktree = m.worktree("demo-feat").display().to_string();
    for line in [
        "model-a@1|dev-back|$HOME;x|",
        "the brief",
        "second line",
        "oops",
        "SPILLWAY_MODEL=model-a@1",
        "SPILLWAY_AGENT_ROLE=dev-back",
        "SPILLWAY_WORKSPACE_SLUG=demo-feat",
        "GIT_AUTHOR_NAME=Jane Doe via Spillway Agent (model-a@1)",
        worktree.as_str(),
    ] {
        assert!(lines.iter().any(|l| l == line), "{line} not in {lines:?}");
    }
    assert!(!lines.iter().any(|l| l.starts_with("CARGO")), "{lines:?}");
    let tail = data(&m.rpc("agent.logs", json!({"slug": "demo-feat", "tail": 1})));
    assert_eq!(tail["lines"].as_array().unwrap().len(), 1);
    text(
        &m.cli(&["agent", "show", "demo-feat"]),
        &["demo-feat  exited  done  dev-back"],
    );

    // What holds the brief and the log is private, and goes with the workspace.
    let folder = m.path("home/.local/state/spillway/agents/demo-feat");
    for name in ["brief", "log", "session.json"] {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(folder.join(name))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "{name}");
    }
    data(&m.rpc("workspace.down", json!({"slug": "demo-feat"})));
    assert!(!folder.exists());
}

#[test]
fn an_agent_is_told_what_the_base_branch_says_and_not_its_own_branch() {
    let m = with_agent("cat; echo \"[$3]\"; if [ -f \"$3\" ]; then cat \"$3\"; fi");
    let run = || {
        data(&m.rpc("agent.start", start_args()));
        assert_eq!(m.finished()["outcome"], "done");
        m.log_lines()
    };
    let at = |lines: &[String], wanted: &str| {
        let found = lines.iter().position(|l| l == wanted);
        found.unwrap_or_else(|| panic!("{wanted} not in {lines:?}"))
    };
    // A project without any definition: said in the log, and the brief goes on.
    let lines = run();
    assert!(lines[0].contains("no definition of dev-back"), "{lines:?}");
    assert!(at(&lines, "the brief") > 0);

    // One that Spillway has not upgraded yet, then the present place, which wins.
    let repo = "home/spillway/demo/repo";
    let definition = |text: &str| format!("---\nname: x\ntools: Read\n---\n\n{text}\n");
    m.write(
        &format!("{repo}/.claude/agents/spillway-dev-back.md"),
        &definition("FORMER"),
    );
    m.commit(&m.repo("demo"));
    at(&run(), "FORMER");
    m.write(
        &format!("{repo}/.spillway/agents/dev-back.md"),
        &definition("DEFINITION"),
    );
    m.write(
        &format!("{repo}/.spillway/agent-instructions.md"),
        "SHARED\n",
    );
    m.write(&format!("{repo}/.spillway/overlays/dev-back.md"), "OURS\n");
    m.commit(&m.repo("demo"));
    // What its own branch says does not count.
    let tree = m.worktree("demo-feat");
    fs::create_dir_all(tree.join(".spillway/overlays")).unwrap();
    fs::write(tree.join(".spillway/overlays/dev-back.md"), "HOSTILE\n").unwrap();
    let ordered = ["SHARED", "DEFINITION", "OURS", "# Your task", "the brief"];
    let lines = run();
    let places = ordered.map(|line| at(&lines, line));
    assert!(places.is_sorted(), "{lines:?}");
    for never in ["FORMER", "HOSTILE", "tools: Read"] {
        assert!(!lines.iter().any(|l| l == never), "{never} in {lines:?}");
    }

    // A command that asks for the file: the brief alone on its input.
    m.write(
        "root/etc/spillway/providers.toml",
        "[providers.fake]\ncommand = [\"agent\", \"{model}\", \"{role}\", \"{instructions}\"]\n",
    );
    let lines = run();
    assert_eq!(lines[0], "the brief", "{lines:?}");
    let file = m.path("home/.local/state/spillway/agents/demo-feat/instructions.md");
    assert!(at(&lines, &format!("[{}]", file.display())) < at(&lines, "OURS"));
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o077, 0);

    // An overlay the project declares and does not have: never left out in silence.
    let declares = "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"demo\"\n\
        [agents.dev-back]\nenabled = true\noverlay = \"docs/gone.md\"\n";
    m.write(&format!("{repo}/.spillway/project.toml"), declares);
    m.commit(&m.repo("demo"));
    let error = failure(&m.rpc("agent.start", start_args()), "not_configured");
    assert!(error["message"].as_str().unwrap().contains("docs/gone.md"));
}

#[test]
fn one_agent_per_workspace_and_stop_ends_all_its_processes() {
    // A child that leaves the process group, as a daemon would.
    // And one that drops its environment, as a program renaming itself may seem to.
    let m = with_agent("setsid sleep 30 & env -i sleep 30 & echo started; sleep 30");
    let started = data(&m.rpc("agent.start", start_args()));
    assert_eq!(started["state"], "running");
    m.wait_for(|| m.log_lines().contains(&"started".into()).then_some(()));
    failure(&m.rpc("agent.start", start_args()), "busy");
    failure(
        &m.rpc("workspace.down", json!({"slug": "demo-feat"})),
        "busy",
    );
    failure(
        &m.rpc(
            "workspace.down",
            json!({"slug": "demo-feat", "force": true}),
        ),
        "busy",
    );
    assert_eq!(m.agent("agent.show")["state"], "running");

    let before = std::time::Instant::now();
    let stopped = m.agent("agent.stop");
    assert_eq!(
        (
            &stopped["state"],
            &stopped["outcome"],
            &stopped["exit_code"]
        ),
        (&json!("exited"), &json!("error"), &Value::Null),
        "{stopped}"
    );
    assert!(before.elapsed() < std::time::Duration::from_secs(20));
    // Again: nothing to do.
    assert_eq!(m.agent("agent.stop")["state"], "exited");
}

#[test]
fn a_session_whose_supervisor_died_is_still_seen_and_stopped() {
    let m = with_agent("echo $PPID > \"$SPILLWAY_AGENT_REPORT\"; sleep 30");
    data(&m.rpc("agent.start", start_args()));
    let report = m.path("home/.local/state/spillway/agents/demo-feat/report.json");
    let supervisor = m.wait_for(|| {
        let text = fs::read_to_string(&report).ok()?;
        text.trim().parse::<u32>().ok()
    });
    let killed = Command::new("/bin/kill")
        .args(["-9", &supervisor.to_string()])
        .status()
        .unwrap();
    assert!(killed.success());
    assert_eq!(m.agent("agent.show")["state"], "running");
    failure(&m.rpc("agent.start", start_args()), "busy");
    let stopped = m.agent("agent.stop");
    assert_eq!(
        (
            &stopped["state"],
            &stopped["outcome"],
            &stopped["finished_at"]
        ),
        (&json!("exited"), &json!("error"), &Value::Null),
        "{stopped}"
    );
}

#[test]
fn the_outcome_follows_the_exit_status_and_the_time_limit() {
    let m = with_agent("exit 3");
    for (body, code, outcome) in [
        ("exit 3", json!(3), "gave-up"),
        ("exit 4", json!(4), "quota"),
        ("exit 1", json!(1), "error"),
        ("sleep 30", Value::Null, "error"),
    ] {
        m.program("agent", body);
        let mut args = start_args();
        args["timeout_seconds"] = json!(1);
        data(&m.rpc("agent.start", args));
        let done = m.finished();
        assert_eq!(
            (&done["exit_code"], &done["outcome"], &done["tokens_in"]),
            (&code, &json!(outcome), &Value::Null),
            "{body}"
        );
    }
}

#[test]
fn a_standard_agent_is_refused_where_isolation_is_required() {
    let m = with_agent("true");
    let conf = "root/etc/spillway/environment.conf";
    let mut top = start_args();
    top["top_level"] = json!(true);
    let refused = |args: &Value, said: &str| {
        let error = failure(&m.rpc("agent.start", args.clone()), "not_permitted");
        assert_eq!(error["details"]["reason"], "isolation_required");
        let message = error["message"].as_str().unwrap();
        assert!(message.contains(said), "{message}");
        assert!(message.contains("agents.isolation") && message.contains("project mode"));
        assert_eq!(m.agent("agent.show")["started_at"], Value::Null);
    };
    // Untrusted until the operator says otherwise, whatever the level.
    m.write(conf, SETTINGS);
    refused(&start_args(), "not trusted");
    m.write(conf, &format!("{SETTINGS}{TRUSTED}"));
    let origin = |url: &str| m.git(&m.repo("demo"), &["config", "remote.origin.url", url]);
    // Another repository in the same folder.
    origin("git@github-other-demo:other/demo.git");
    refused(&start_args(), "github.com/other/demo");
    origin("https://github.com/Acme/demo");
    // Shared with another role: the top level only.
    m.write(
        conf,
        &format!("{SETTINGS}{TRUSTED}SPILLWAY_ROLES=dev,runner\n"),
    );
    refused(&top, "shared");
    top["top_level"] = json!("yes");
    failure(&m.rpc("agent.start", top.clone()), "invalid_request");
    data(&m.rpc("agent.start", start_args()));
    m.finished();
    // Alone on its environment.
    m.write(conf, &format!("{SETTINGS}{TRUSTED}SPILLWAY_ROLES=dev\n"));
    top["top_level"] = json!(true);
    data(&m.rpc("agent.start", top));
    m.finished();
}

const TRUST_LIST: &str = "root/var/lib/spillway/operator/trusted-repos.json";

impl Machine {
    /// `trust ...` under the operator account, which declares nothing.
    fn trust(&self, args: &[&str]) -> Output {
        self.command(&[&["trust"], args, &["--json"]].concat())
            .env("SPILLWAY_TEST_UID", self.operator.to_string())
            .env("HOME", self.path("home-operator"))
            .output()
            .unwrap()
    }

    fn isolation_check(&self) -> Value {
        let report = data(&self.rpc("environment.check", json!({})));
        let checks = report["checks"].as_array().unwrap();
        checks
            .iter()
            .find(|c| c["id"] == "isolation")
            .unwrap()
            .clone()
    }
}

#[test]
fn the_operator_account_keeps_the_trusted_repositories() {
    let m = with_agent("true");
    let conf = "root/etc/spillway/environment.conf";
    let old = "SPILLWAY_TRUSTED_REPOS=github.com/acme/old\n";
    m.write(conf, &format!("{SETTINGS}{old}"));
    let listed = data(&m.rpc("trust.list", json!({})));
    assert_eq!(
        listed,
        json!({"repositories": ["github.com/acme/old"], "source": "settings",
               "shared": true, "problem": null})
    );
    failure(&m.rpc("agent.start", start_args()), "not_permitted");

    // The agents' account changes nothing, whatever it declares.
    for actor in ["operator", "orchestrator", "a/b@1"] {
        for verb in ["add", "remove"] {
            let words = ["trust", verb, "github.com/acme/demo", "--actor", actor];
            failure(&m.cli(&[&words[..], &["--json"]].concat()), "not_permitted");
        }
    }
    assert!(!m.path(TRUST_LIST).exists());
    for bad in [
        "github.com/acme/*",
        "demo",
        "https://github.com/acme/demo",
        "github.com/a/b,github.com/c/d",
    ] {
        failure(&m.trust(&["add", bad]), "invalid_request");
    }

    // What root trusted until now is kept.
    let done = data(&m.trust(&["add", "github.com/Acme/demo"]));
    let both = json!(["github.com/acme/old", "github.com/Acme/demo"]);
    assert_eq!(
        (&done["repositories"], &done["source"], &done["shared"]),
        (&both, &json!("operator"), &Value::Null)
    );
    assert_eq!(data(&m.rpc("trust.list", json!({})))["repositories"], both);
    data(&m.rpc("agent.start", start_args()));
    m.finished();
    let journal = m.read("home-operator/.local/state/spillway/calls.jsonl");
    let line: Value = serde_json::from_str(journal.lines().last().unwrap()).unwrap();
    assert_eq!(
        (&line["command"], &line["target"]),
        (&json!("trust.add"), &json!("github.com/Acme/demo"))
    );

    // From then on the setting is not read: what is removed does not come back.
    m.write(conf, &format!("{SETTINGS}{TRUSTED}"));
    let check = m.isolation_check();
    let message = check["message"].as_str().unwrap();
    assert!(message.contains("no longer read"), "{message}");
    data(&m.trust(&["remove", "github.com/acme/DEMO"]));
    failure(&m.rpc("agent.start", start_args()), "not_permitted");
    data(&m.trust(&["remove", "github.com/acme/old"]));
    let empty = data(&m.rpc("trust.list", json!({})));
    assert_eq!(empty["repositories"], json!([]));
    failure(&m.rpc("agent.start", start_args()), "not_permitted");
}

#[test]
fn a_list_of_trusted_repositories_that_cannot_be_relied_on_trusts_nothing() {
    let m = with_agent("true");
    let conf = "root/etc/spillway/environment.conf";
    data(&m.trust(&["add", "github.com/acme/demo"]));
    // The setting is not a way round.
    m.write(conf, &format!("{SETTINGS}{TRUSTED}"));
    let refused = |why: &str| {
        failure(&m.rpc("agent.start", start_args()), "not_permitted");
        let listed = data(&m.rpc("trust.list", json!({})));
        assert_eq!(listed["repositories"], json!([]));
        assert!(
            listed["problem"].as_str().unwrap().contains(why),
            "{listed}"
        );
        assert_eq!(m.isolation_check()["ok"], false);
    };
    let folder = m.path("root/var/lib/spillway/operator");
    for path in [folder.clone(), m.path(TRUST_LIST)] {
        let before = fs::metadata(&path).unwrap().permissions();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o777)).unwrap();
        refused("can be written by another account");
        fs::set_permissions(&path, before).unwrap();
    }
    m.write("root/etc/passwd", "");
    refused("no operator account");
    m.accounts();
    let good = m.read(TRUST_LIST);
    m.write(TRUST_LIST, "{}");
    refused("not readable");
    failure(&m.trust(&["add", "github.com/acme/demo"]), "not_configured");
    m.write(TRUST_LIST, &good);
    data(&m.rpc("agent.start", start_args()));
    m.finished();
}

const CONTAINERS: &str = "[agents]\nisolation = \"container\"\n\
                          image = \"docker.io/library/node:22@sha256:\
                          0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\"\n";

/// `agent.start` is refused, says why, and leaves no session.
#[track_caller]
fn no_agent(m: &Machine, why: &str) {
    let error = failure(&m.rpc("agent.start", start_args()), "not_configured");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains(why), "{message}");
    assert_eq!(m.agent("agent.show")["started_at"], Value::Null);
}

#[test]
fn no_agent_runs_on_the_environment_for_a_project_that_asks_for_containers() {
    let m = with_agent("true");
    let repo = m.repo("demo");
    let in_clone = m.path("home/spillway/demo/repo/.spillway/project.toml");
    let in_worktree = m.worktree("demo-feat").join(".spillway/project.toml");

    // At the base branch, whatever the worktree says.
    fs::write(&in_clone, format!("{DEFINITION}{CONTAINERS}")).unwrap();
    m.commit(&repo);
    no_agent(&m, "[providers.fake.container]");
    fs::remove_file(&in_worktree).unwrap();
    no_agent(&m, "[providers.fake.container]");

    // In the worktree, the base branch saying nothing.
    fs::write(&in_clone, DEFINITION).unwrap();
    m.commit(&repo);
    fs::write(&in_worktree, format!("{DEFINITION}{CONTAINERS}")).unwrap();
    no_agent(&m, "[providers.fake.container]");

    // `standard`, said aloud.
    fs::write(
        &in_worktree,
        format!("{DEFINITION}[agents]\nisolation = \"standard\"\n"),
    )
    .unwrap();
    data(&m.rpc("agent.start", start_args()));
    assert_eq!(m.finished()["outcome"], "done");
}

#[test]
fn no_agent_runs_when_the_isolation_of_the_project_cannot_be_read() {
    let m = with_agent("true");
    let repo = m.repo("demo");
    let in_clone = m.path("home/spillway/demo/repo/.spillway/project.toml");
    let in_worktree = m.worktree("demo-feat").join(".spillway/project.toml");

    for text in ["not toml [", "[agents]\nisolation = \"maybe\"\n"] {
        fs::write(&in_worktree, text).unwrap();
        no_agent(&m, "cannot be read");
    }
    // A link that leaves the worktree is not followed.
    fs::remove_file(&in_worktree).unwrap();
    std::os::unix::fs::symlink(&in_clone, &in_worktree).unwrap();
    no_agent(&m, "cannot be read");

    fs::remove_file(&in_worktree).unwrap();
    fs::write(&in_clone, "not toml [").unwrap();
    m.commit(&repo);
    no_agent(&m, "cannot be read");
}

#[test]
fn agents_are_started_only_as_configured_and_not_by_agents() {
    let m = with_agent("true");
    for (change, value, code) in [
        ("provider", json!("unknown"), "not_configured"),
        ("provider", json!("gone"), "not_configured"),
        ("role", json!("root"), "invalid_request"),
        ("model", json!("--dangerous"), "invalid_request"),
        ("model", json!("a b"), "invalid_request"),
        ("brief", json!(""), "invalid_request"),
        ("brief", json!("x".repeat(65 * 1024)), "invalid_request"),
        ("attempt", json!(0), "invalid_request"),
        ("timeout_seconds", json!(90_000), "invalid_request"),
        ("argv", json!(["sh"]), "invalid_request"),
        ("env", json!({"A": "b"}), "invalid_request"),
        ("slug", json!("other"), "unknown_workspace"),
    ] {
        let mut args = start_args();
        args[change] = value;
        failure(&m.rpc("agent.start", args), code);
    }
    let brief = m.path("brief.txt");
    fs::write(&brief, "from a file").unwrap();
    let brief = brief.display().to_string();
    let line = |actor| {
        [
            "agent",
            "start",
            "demo-feat",
            "--role",
            "dev-back",
            "--provider",
            "fake",
            "--model",
            "model-a",
            "--brief-file",
            &brief,
            "--attempt",
            "1",
            "--timeout-seconds",
            "30",
            "--actor",
            actor,
            "--json",
        ]
    };
    failure(&m.cli(&line("mistral/devstral-2@25.12")), "not_permitted");
    failure(
        &m.cli(&["agent", "stop", "demo-feat", "--json"]),
        "not_permitted",
    );
    data(&m.cli(&line("operator")));
    m.finished();
}

#[test]
fn changes_list_what_the_branch_holds_beyond_its_base() {
    let m = Machine::new();
    data(&m.up("feat"));
    let args = json!({"slug": "demo-feat", "base": "main"});
    let start = data(&m.rpc("workspace.changes", args.clone()));
    assert_eq!(
        (&start["clean"], &start["commits"], &start["files"]),
        (&json!(true), &json!(0), &json!([]))
    );

    let worktree = m.worktree("demo-feat").display().to_string();
    fs::write(m.worktree("demo-feat").join("README"), "y\nz\n").unwrap();
    fs::write(m.worktree("demo-feat").join("img"), b"\0\x01").unwrap();
    m.commit(&worktree);
    fs::write(m.worktree("demo-feat").join("left"), "x").unwrap();
    let changed = data(&m.rpc("workspace.changes", args));
    assert_eq!(
        (&changed["clean"], &changed["dirty_files"]),
        (&json!(false), &json!(1))
    );
    assert!(!changed["subject"].as_str().unwrap().is_empty());
    assert_eq!(changed["commits"], 1);
    assert_ne!(changed["commit"], start["commit"]);
    assert_eq!(changed["commit"].as_str().unwrap().len(), 40);
    assert_eq!(
        changed["files"],
        json!([
            {"path": "README", "added": 2, "removed": 1},
            {"path": "img", "added": null, "removed": null},
        ])
    );
    for base in ["--output=/tmp/x", "nothing"] {
        let args = json!({"slug": "demo-feat", "base": base});
        failure(&m.rpc("workspace.changes", args), "invalid_request");
    }
    text(
        &m.cli(&["workspace", "changes", "demo-feat", "--base", "main"]),
        &["dirty", "README"],
    );
}

#[test]
fn providers_are_listed_and_tested_on_demand() {
    let m = with_agent("true");
    let listed = data(&m.rpc("provider.check", json!({})));
    assert_eq!(
        listed["providers"],
        json!([
            {"provider": "fake", "configured": true, "responds": null},
            {"provider": "gone", "configured": false, "responds": null},
        ])
    );
    let tested = data(&m.rpc("provider.check", json!({"test": true})));
    assert_eq!(tested["providers"][0]["responds"], true);
    m.program("agent-test", "exit 1");
    text(
        &m.cli(&["provider", "check", "--test"]),
        &["fake  configured  does not respond"],
    );
    m.write("root/etc/spillway/providers.toml", "providers = 3");
    failure(&m.rpc("provider.check", json!({})), "not_configured");
}

#[test]
fn providers_are_tested_side_by_side() {
    let m = with_agent("true");
    m.write(
        "root/etc/spillway/providers.toml",
        "[providers.a]\ncommand = [\"agent\"]\ntest = [\"meets\", \"a\", \"b\"]\n\
         [providers.b]\ncommand = [\"agent\"]\ntest = [\"meets\", \"b\", \"a\"]\n",
    );
    // Each one only answers once the other has started.
    m.program(
        "meets",
        "cd \"$(dirname \"$0\")\" && touch \"met-$1\"\nfor _ in $(seq 100); do\n\
         [ ! -e \"met-$2\" ] || exit 0\nsleep 0.05\ndone\nexit 1",
    );
    let tested = data(&m.rpc("provider.check", json!({"test": true})));
    assert_eq!(tested["providers"][0]["responds"], true);
    assert_eq!(tested["providers"][1]["responds"], true);
}

#[test]
fn a_program_is_given_its_own_name_of_the_model() {
    let m = with_agent("echo \"$1 $SPILLWAY_MODEL\"");
    let file = "root/etc/spillway/providers.toml";
    let named = "[providers.fake.models]\n\"model-a@1\" = \"a-1\"\n";
    m.write(file, &format!("{}{named}", m.read(file)));
    data(&m.rpc("agent.start", start_args()));
    m.finished();
    assert_eq!(m.log_lines().last().unwrap(), "a-1 model-a@1");
    m.write(file, &format!("{}\"x@1\" = \"--x\"\n", m.read(file)));
    failure(&m.rpc("provider.check", json!({})), "not_configured");
}

#[test]
fn the_providers_of_a_remote_environment_are_only_previewed() {
    let m = with_agent("true");
    let shown = data(&m.rpc("provider.show", json!({})));
    assert_eq!(shown["editable"], false);
    assert_eq!(shown["providers"][0]["provider"], "fake");
    let new = |dry_run: bool| json!({"provider": "new", "command": ["agent", "{model}"], "dry_run": dry_run});
    let before = m.read("root/etc/spillway/providers.toml");
    let preview = data(&m.rpc("provider.set", new(true)));
    assert!(preview["section"]
        .as_str()
        .unwrap()
        .contains("[providers.new]"));
    // Whoever asks: the file is root's.
    for (command, args) in [
        ("provider.set", new(false)),
        ("provider.set-key", json!({"provider": "fake", "key": "k"})),
        ("provider.remove", json!({"provider": "fake"})),
    ] {
        failure(&m.rpc(command, args), "not_permitted");
    }
    assert_eq!(m.read("root/etc/spillway/providers.toml"), before);
    // `~` would be the folder of the agents, not of root.
    let home = json!({"provider": "new", "command": ["~/agent"], "dry_run": true});
    failure(&m.rpc("provider.set", home), "invalid_request");
}

const TESTS: &str = "[tests.unit]\ntool = \"make\"\ncommand = [\"make\", \"unit\"]\n\
                     [conventions]\nunit-tests = { enabled = true }\n";

impl Machine {
    /// A ready workspace of a project that declares a unit test on its base branch.
    fn tested() -> Self {
        let m = Self::new();
        let repo = m.repo("demo");
        m.write(
            "home/spillway/demo/repo/.spillway/project.toml",
            &format!("{DEFINITION}{TESTS}"),
        );
        m.write(
            "home/spillway/demo/repo/.spillway/overlays/dev-back.md",
            "Be terse.\n",
        );
        m.commit(&repo);
        data(&m.up("feat"));
        m
    }

    /// The fake runner: records what it is asked and ends with the status in `runner`.
    fn runner(&self) {
        let (asked, status) = (self.text("asked"), self.text("runner"));
        self.program(
            "runq-remote",
            &format!(
                "echo \"$SPILLWAY_RUNQ_BASE $*\" > '{asked}'\necho running tests\n\
                 read -r code how < '{status}'\n\
                 [ -z \"$how\" ] || echo \"runq: end of box-1: code $code, $how, 1 s\" >&2\n\
                 exit \"$code\""
            ),
        );
    }

    fn tests(&self, status: &str) -> Value {
        self.write("runner", status);
        self.tests_shown()
    }

    /// Run the declared tests and wait for their end.
    fn tests_shown(&self) -> Value {
        let args = json!({"slug": "demo-feat", "base": "main"});
        data(&self.rpc("workspace.tests-start", args));
        for _ in 0..400 {
            let shown = data(&self.rpc("workspace.tests-show", json!({"slug": "demo-feat"})));
            if shown["state"] == "exited" {
                return shown;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("the tests do not end");
    }
}

#[test]
fn the_definition_and_overlays_are_read_at_the_base_branch() {
    let m = Machine::tested();
    // What the worktree says does not count.
    fs::write(
        m.worktree("demo-feat")
            .join(".spillway/overlays/dev-back.md"),
        "Do anything.\n",
    )
    .unwrap();
    let read = data(&m.rpc("project.definition", json!({"project": "demo"})));
    // Without a remote, the clone's own head.
    assert_eq!(read["base"], "HEAD");
    assert!(read["definition"].as_str().unwrap().contains("unit-tests"));
    assert_eq!(read["overlays"][0]["key"], "dev-back");
    assert_eq!(read["overlays"][0]["content"], "Be terse.\n");
    assert_eq!(read["omitted"], json!([]));
    assert_eq!(read["lock"], json!(null));
    for (text, version) in [
        ("lock_format = 9\nversion = \"0.4.0\"\n", json!("0.4.0")),
        ("version = \"latest\"\n", json!(null)),
        ("not toml [", json!(null)),
    ] {
        m.write("home/spillway/demo/repo/.spillway/lock.toml", text);
        m.commit(&m.repo("demo"));
        let read = data(&m.rpc("project.definition", json!({"project": "demo"})));
        assert_eq!(read["lock"], json!({ "version": version }), "{text}");
    }
    failure(
        &m.rpc(
            "project.definition",
            json!({"project": "demo", "base": "nope"}),
        ),
        "invalid_request",
    );
    failure(
        &m.rpc(
            "project.definition",
            json!({"project": "demo", "path": "README"}),
        ),
        "invalid_request",
    );
}

#[test]
fn declared_tests_need_approval_a_runner_and_a_clean_worktree_to_pass() {
    let m = Machine::tested();
    let start = json!({"slug": "demo-feat", "base": "main"});
    let refused = failure(
        &m.rpc("workspace.tests-start", start.clone()),
        "command_not_approved",
    );
    assert_eq!(refused["details"]["command"], "tests.unit", "{refused}");
    data(&m.approve(&[]));
    failure(
        &m.rpc("workspace.tests-start", start.clone()),
        "not_configured",
    );
    m.runner();
    // What the runner is asked to end with, the outcome, and whether it says the command ran.
    for (status, outcome) in [
        ("0 done", "passed"),
        ("1 done", "red"),
        // A test tool may end with any status, those of the runner's own failures too.
        ("2 done", "red"),
        ("64 done", "red"),
        ("69 done", "red"),
        ("69", "runner_unreachable"),
        ("124 timeout", "timeout"),
        ("130 cancelled", "cancelled"),
        // A refused request, of an older runner or of this one, or a broken client.
        ("2", "error"),
        ("64", "error"),
        ("1", "error"),
    ] {
        let done = m.tests(status);
        assert_eq!(done["outcome"], outcome, "{status}: {done}");
    }
    assert_eq!(
        m.read("asked"),
        "origin/main --label demo-feat -- make unit\n"
    );
    fs::write(m.worktree("demo-feat").join("left"), "x").unwrap();
    failure(&m.rpc("workspace.tests-start", start), "worktree_dirty");
}

const HERE: &str = "home/.local/state/spillway/tests/demo-feat/here";

impl Machine {
    /// A workstation without a runner, whose project declares an image and what prepares a run.
    /// `body` is what runs in the container of the tests, from their checkout.
    fn workstation(runs: &str, body: &str) -> Self {
        let m = Self::tested();
        let definition = format!("{DEFINITION}{TESTS}{runs}");
        m.write(
            "home/spillway/demo/repo/.spillway/project.toml",
            &definition,
        );
        m.commit(&m.repo("demo"));
        fs::remove_file(m.path("root/etc/spillway/environment.conf")).unwrap();
        m.write("home/.config/spillway/environment.conf", SETTINGS);
        m.program("in-container", body);
        let labels = json!({"io.spillway.run": "demo-feat", "io.spillway.kind": "run"});
        m.engine_for("tests-demo-feat", &labels, &m.path(&format!("{HERE}/tree")));
        let slug = ["project", "approve", "demo", "--workspace", "demo-feat"];
        let shown = data(&m.cli(&[&slug[..], &["--actor", "operator", "--json"]].concat()));
        let fingerprint = shown["fingerprint"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let given = [
            "--fingerprint",
            &fingerprint,
            "--actor",
            "operator",
            "--json",
        ];
        data(&m.cli(&[&slug[..], &given].concat()));
        m
    }
}

#[test]
fn a_workstation_without_a_runner_runs_the_tests_in_a_container() {
    let runs = format!(
        "[runs]\nimage = \"{NODE}\"\nprepare = [\"make\", \"deps\"]\n\
         env_template = \".env.test\"\nenv = {{ TZ = \"UTC\" }}\n"
    );
    let m = Machine::workstation(&runs, "");
    m.write("home/spillway/demo/repo/.env.test", "KEY=value\n");
    m.commit(&m.repo("demo"));
    // What Git does not know stays in the worktree, and a link of the commit is not followed.
    let (tree, outside) = (m.worktree("demo-feat"), m.path("outside"));
    fs::write(&outside, "kept").unwrap();
    std::os::unix::fs::symlink(&outside, tree.join(".env")).unwrap();
    fs::write(tree.join(".gitignore"), "secret\n").unwrap();
    m.commit(&tree.display().to_string());
    fs::write(tree.join("secret"), "s3cret").unwrap();
    let engine = m.text("engine");
    let body = format!(
        "[ ! -e secret ] || exit 9\ncat .env\necho \"$(tail -n 1 '{engine}/created-a')\"\n\
         mkdir -p ../home/cache; chmod 500 ../home/cache\n\
         [ \"$(tail -n 1 '{engine}/created-a')\" = deps ] && touch prepared && exit 0\n\
         [ -e prepared ] || exit 8\nexit \"$(cat '{engine}/status' 2>/dev/null || echo 0)\""
    );
    m.program("in-container", &body);
    let done = m.tests_shown();
    assert_eq!(done["outcome"], "passed", "{done}");
    let printed = done["lines"].as_array().unwrap();
    for line in [
        "KEY=value",
        "deps",
        "unit",
        "gateway: refused: a.example.net",
    ] {
        assert!(printed.contains(&json!(line)), "{line}: {done}");
    }
    let created = m.read("engine/created-a");
    for part in [
        "--read-only=true",
        "--cap-drop=all",
        &format!("{NODE}\nmake\nunit\n"),
        "TZ=UTC\n",
        "HTTPS_PROXY=http://gateway:3128\n",
    ] {
        assert!(created.contains(part), "{part:?} not in {created}");
    }
    let mounts: Vec<&str> = created
        .lines()
        .filter(|l| l.starts_with("type=bind"))
        .filter_map(|l| l.split(",dst=").nth(1)?.split(",relabel").next())
        .collect();
    assert_eq!(
        mounts,
        [
            "/workspace,ro=false",
            "/workspace/.git,ro=true",
            "/home/agent,ro=false"
        ]
    );
    assert_eq!(m.read("outside"), "kept");
    assert!(!m.path(HERE).exists() && !tree.join("prepared").exists());
    let trees = m.git(&m.repo("demo"), &["worktree", "list", "--porcelain"]);
    assert_eq!(trees.matches("worktree ").count(), 2, "{trees}");
    // The one of the application.
    assert_eq!(m.containers(), 1);

    m.write("engine/status", "3");
    let done = m.tests_shown();
    let ended = (&done["outcome"], &done["command"], &done["exit_code"]);
    assert_eq!(
        ended,
        (&json!("red"), &json!("tests.unit"), &json!(3)),
        "{done}"
    );

    // A runner comes first as soon as there is one.
    m.runner();
    assert_eq!(m.tests("0 done")["outcome"], "passed");
    assert!(m.read("asked").contains("-- make unit"));
}

#[test]
fn tests_in_a_container_need_an_image_that_is_there() {
    let start = json!({"slug": "demo-feat", "base": "main"});
    let refused = |m: &Machine, why: &str| {
        let error = failure(
            &m.rpc("workspace.tests-start", start.clone()),
            "not_configured",
        );
        assert!(error["message"].as_str().unwrap().contains(why), "{error}");
    };
    refused(&Machine::workstation("", "exit 0"), "runs.image");
    let undecided = "[runs]\nimage = \"to-be-decided\"\n";
    refused(&Machine::workstation(undecided, "exit 0"), "runs.image");
    // The image of the agents does when the runs have none of their own.
    let agents = format!("[agents]\nimage = \"{NODE}\"\n");
    let m = Machine::workstation(&agents, "exit 0");
    m.write("engine/no-image", "");
    refused(&m, "is not on this environment");
    fs::remove_file(m.path("engine/no-image")).unwrap();
    assert_eq!(m.tests_shown()["outcome"], "passed");
    // A workstation that names a runner waits for it.
    let named = format!("{SETTINGS}SPILLWAY_RUNNER=box\n");
    m.write("home/.config/spillway/environment.conf", &named);
    refused(&m, "runq-remote is not installed");
}

#[test]
fn test_runs_take_turns_and_leave_with_their_workspace() {
    let runs = format!("[runs]\nimage = \"{NODE}\"\n");
    let m = Machine::workstation(&runs, "sleep 30");
    let turn = m.path("home/.local/state/spillway/tests");
    fs::create_dir_all(&turn).unwrap();
    let turn = fs::File::create(turn.join("turn.lock")).unwrap();
    turn.lock().unwrap();
    let args = json!({"slug": "demo-feat", "base": "main"});
    data(&m.rpc("workspace.tests-start", args.clone()));
    std::thread::sleep(std::time::Duration::from_millis(500));
    let shown = data(&m.rpc("workspace.tests-show", json!({"slug": "demo-feat"})));
    assert_eq!(shown["state"], "running", "{shown}");
    assert_eq!(m.containers(), 1);
    turn.unlock().unwrap();
    m.wait_for(|| m.path("engine/containers/a").exists().then_some(()));
    failure(&m.rpc("workspace.tests-start", args), "busy");
    data(&m.rpc(
        "workspace.down",
        json!({"slug": "demo-feat", "force": true}),
    ));
    assert!(!m.path("engine/containers/a").exists() && !m.path("engine/containers/b").exists());
    assert!(!m.path(HERE).exists());
}

/// Its supervisor has nothing at work that could be ended in its place.
#[test]
fn a_test_run_that_waits_for_its_turn_ends_with_its_workspace() {
    let m = Machine::workstation(&format!("[runs]\nimage = \"{NODE}\"\n"), "sleep 30");
    let folder = m.path("home/.local/state/spillway/tests");
    fs::create_dir_all(&folder).unwrap();
    let turn = fs::File::create(folder.join("turn.lock")).unwrap();
    turn.lock().unwrap();
    let args = json!({"slug": "demo-feat", "base": "main"});
    data(&m.rpc("workspace.tests-start", args));
    let down = json!({"slug": "demo-feat", "force": true});
    data(&m.rpc("workspace.down", down));
    turn.unlock().unwrap();
    // More than the time between two looks at the turn.
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert!(!folder.join("demo-feat").exists());
    assert!(!m.path("engine/created-a").exists());
    turn.try_lock().unwrap();
}

#[test]
fn a_project_with_e2e_tests_passes_only_when_they_passed_too() {
    let m = Machine::new();
    let repo = m.repo("demo");
    let e2e = "[tests.e2e]\ntool = \"make\"\ncommand = [\"make\", \"e2e\"]\n";
    m.write(
        "home/spillway/demo/repo/.spillway/project.toml",
        &format!("{DEFINITION}{e2e}{TESTS}"),
    );
    m.commit(&repo);
    data(&m.up("feat"));
    let start = json!({"slug": "demo-feat", "base": "main"});
    failure(
        &m.rpc("workspace.tests-start", start.clone()),
        "command_not_approved",
    );
    data(&m.approve(&[]));
    // No runner client.
    failure(&m.rpc("workspace.tests-start", start), "not_configured");
    // The unit tests pass; the end-to-end ones end as the file says.
    let status = m.text("e2e");
    m.program(
        "runq-remote",
        &format!(
            "case \"$*\" in *' e2e') read -r code how < '{status}' ;; *) code=0 how=done ;; esac\n\
             [ -z \"$how\" ] || echo \"runq: end of box-1: code $code, $how, 1 s\" >&2\n\
             exit \"$code\""
        ),
    );
    for (status, outcome) in [
        ("1 done", "red"),
        ("2 done", "red"),
        ("69", "runner_unreachable"),
        ("64", "error"),
        ("124 timeout", "timeout"),
        ("0 done", "passed"),
    ] {
        m.write("e2e", status);
        let done = m.tests_shown();
        assert_eq!(done["outcome"], outcome, "{status}: {done}");
        if outcome != "passed" {
            assert_eq!(done["command"], "tests.e2e", "{done}");
        }
    }
}

const RULES: &str = "schema_version = 1\n\
    [rules.nightly]\ntitle = \"Nightly\"\non = \"schedule\"\nat = \"03:00\"\nrun = [\"make\", \"audit\"]\n\
    [rules.review]\ntitle = \"Review\"\non = \"push\"\nagent = \"review-code\"\nlevel = 1\n\
    instructions = \"x\"\n";

impl Machine {
    /// A project with rules on its base branch, and an older commit without them.
    fn with_rules() -> (Self, String) {
        let m = Self::new();
        let repo = m.repo("demo");
        let old = m.git(&repo, &["rev-parse", "HEAD"]).trim().to_string();
        m.write("home/spillway/demo/repo/.spillway/rules.toml", RULES);
        m.commit(&repo);
        (m, old)
    }

    fn rule_shown(&self, id: &str) -> Value {
        self.wait_for(|| {
            let shown = data(&self.rpc("rule.show", json!({ "id": id })));
            (shown["state"] == "exited").then_some(shown)
        })
    }
}

fn nightly(commit: &str, id: &str) -> Value {
    json!({"project": "demo", "rule": "nightly", "base": "main", "commit": commit, "id": id})
}

#[test]
fn a_rule_runs_the_command_of_the_base_branch_on_the_commit_of_the_event() {
    let (m, old) = Machine::with_rules();
    let refused = failure(
        &m.rpc("rule.start", nightly(&old, "a-1")),
        "command_not_approved",
    );
    assert_eq!(refused["details"]["command"], "rules.nightly", "{refused}");
    assert!(!m.path("home/.local/state/spillway/rules/a-1").exists());
    let shown = data(&m.approve(&[]));
    let names: Vec<_> = shown["commands"].as_array().unwrap().iter().collect();
    assert_eq!(names[2]["command"], "rules.nightly", "{shown}");
    failure(&m.rpc("rule.start", nightly(&old, "a-1")), "not_configured");

    let (asked, seen) = (m.text("asked"), m.text("seen"));
    m.program(
        "runq-remote",
        &format!(
            "echo \"$SPILLWAY_RUNQ_BASE $SPILLWAY_WORKSPACE_SLUG $*\" >> '{asked}'\n\
             /usr/bin/git rev-parse HEAD > '{seen}'\necho auditing\n\
             echo \"runq: end of box-1: code 3, done, 1 s\" >&2\nexit 3"
        ),
    );
    data(&m.rpc("rule.start", nightly(&old, "a-1")));
    let done = m.rule_shown("a-1");
    assert_eq!(
        (&done["outcome"], &done["exit_code"], &done["commit"]),
        (&json!("red"), &json!(3), &json!(old)),
        "{done}"
    );
    // The two streams arrive in any order.
    let printed = done["lines"].as_array().unwrap();
    assert!(printed.contains(&json!("auditing")), "{done}");
    assert_eq!(
        m.read("seen").trim(),
        old,
        "the commit of the event, not the base's"
    );
    // Asked again after a lost answer: the same run, not another one.
    data(&m.rpc("rule.start", nightly(&old, "a-1")));
    assert_eq!(
        m.read("asked"),
        "origin/main  --label rule nightly -- make audit\n"
    );
    // Nothing is left: no worktree, no branch, no workspace.
    let trees = m.git(&m.repo("demo"), &["worktree", "list", "--porcelain"]);
    assert_eq!(trees.matches("worktree ").count(), 1, "{trees}");
    assert_eq!(
        data(&m.rpc("workspace.list", json!({})))["workspaces"],
        json!([])
    );
}

#[test]
fn a_commit_that_changes_the_script_of_a_rule_is_not_run() {
    let (m, _) = Machine::with_rules();
    let repo = m.repo("demo");
    let rules = RULES.replace(r#"["make", "audit"]"#, r#"["sh", "audit.sh"]"#);
    assert_ne!(rules, RULES);
    m.write("home/spillway/demo/repo/.spillway/rules.toml", &rules);
    m.write("home/spillway/demo/repo/audit.sh", "echo audit\n");
    m.commit(&repo);
    let good = m.git(&repo, &["rev-parse", "HEAD"]).trim().to_string();
    data(&m.approve(&[]));
    m.write("home/spillway/demo/repo/audit.sh", "echo pwned\n");
    m.commit(&repo);
    let changed = m.git(&repo, &["rev-parse", "HEAD"]).trim().to_string();
    m.program("runq-remote", "exit 0");
    let refused = failure(
        &m.rpc("rule.start", nightly(&changed, "b")),
        "command_not_approved",
    );
    assert_eq!(refused["details"]["files"], json!(["audit.sh"]));
    let trees = m.git(&repo, &["worktree", "list", "--porcelain"]);
    assert_eq!(trees.matches("worktree ").count(), 1, "{trees}");
    data(&m.rpc("rule.start", nightly(&good, "c")));
    m.rule_shown("c");
}

#[test]
fn only_a_run_of_the_base_branch_can_be_started_and_not_by_agents() {
    let (m, old) = Machine::with_rules();
    data(&m.approve(&[]));
    let with = |name: &str, value: &str| {
        let mut args = nightly(&old, "a-1");
        args[name] = value.into();
        m.rpc("rule.start", args)
    };
    for (name, value) in [
        ("rule", "review"),
        ("rule", "nobody"),
        ("rule", "../x"),
        ("commit", "main"),
        ("commit", "0123456789abcdef0123456789abcdef01234567"),
        ("id", "../../x"),
    ] {
        failure(&with(name, value), "invalid_request");
    }
    failure(&m.rpc("rule.show", json!({"id": "a-1"})), "unknown_run");
    let args = [
        "rule", "start", "demo", "nightly", "--base", "main", "--commit", &old, "--id", "a",
        "--json", "--actor",
    ];
    failure(
        &m.cli(&[&args[..], &["acme/one@1"]].concat()),
        "not_permitted",
    );
}

#[test]
fn the_rules_and_the_refs_of_the_forge_are_read() {
    let (m, old) = Machine::with_rules();
    let read = data(&m.rpc("project.definition", json!({"project": "demo"})));
    assert_eq!(read["rules"], RULES);

    let repo = m.repo("demo");
    let forge = m.text("forge.git");
    m.git(&repo, &["clone", "--quiet", "--bare", &repo, &forge]);
    m.git(&repo, &["remote", "add", "origin", &forge]);
    for (name, commit) in [
        ("refs/heads/fix/a", "HEAD"),
        ("refs/pull/7/head", old.as_str()),
        ("refs/pull/7/merge", old.as_str()),
        ("refs/pull/12/head", old.as_str()),
    ] {
        let id = m.git(&repo, &["rev-parse", commit]);
        m.git(&forge, &["update-ref", name, id.trim()]);
    }
    let refs = data(&m.rpc("project.refs", json!({"project": "demo"})));
    let names: Vec<_> = refs["branches"].as_array().unwrap().iter().collect();
    assert_eq!(
        (&names[0]["name"], &names[1]["name"]),
        (&json!("fix/a"), &json!("main"))
    );
    assert_eq!(
        refs["pull_requests"],
        json!([{"number": 12, "commit": old}, {"number": 7, "commit": old}])
    );
    assert_eq!(refs["truncated"], false);

    fs::remove_dir_all(&forge).unwrap();
    failure(
        &m.rpc("project.refs", json!({"project": "demo"})),
        "runtime_error",
    );
    // A file that is not text is said, not given.
    fs::write(
        m.path("home/spillway/demo/repo/.spillway/rules.toml"),
        [0xff],
    )
    .unwrap();
    m.commit(&repo);
    let args = json!({"project": "demo", "base": "HEAD"});
    let read = data(&m.rpc("project.definition", args));
    assert_eq!(read["rules"], json!(null));
    assert_eq!(read["omitted"], json!([".spillway/rules.toml"]));
}

#[test]
fn the_key_of_an_orchestrator_reaches_its_own_projects_only() {
    let m = Machine::new();
    m.project("other", None);
    for project in ["demo", "other"] {
        let remote = format!("git@github-acme-{project}:acme/{project}.git");
        m.git(&m.repo(project), &["remote", "add", "origin", &remote]);
        data(&m.rpc("workspace.up", json!({"repo": project, "branch": "feat"})));
    }
    m.write("home/.local/state/spillway/rules/r-1/project", "other");
    let gate = |command: &str, args: Value| {
        let mut gate = m.command(&["gate", "orchestrator", "demo", "absent"]);
        gate.env("SSH_ORIGINAL_COMMAND", "spillway-env rpc");
        let request = json!({"contract": 1, "command": command, "actor": "orchestrator",
                             "args": args});
        let mut child = gate.stdin(Stdio::piped()).spawn().unwrap();
        let mut input = child.stdin.take().unwrap();
        input.write_all(request.to_string().as_bytes()).unwrap();
        drop(input);
        child.wait_with_output().unwrap()
    };
    // Its own.
    for (command, args) in [
        ("workspace.up", json!({"repo": "demo", "branch": "feat"})),
        (
            "workspace.changes",
            json!({"slug": "demo-feat", "base": "main"}),
        ),
        ("agent.show", json!({"slug": "demo-feat"})),
        ("project.definition", json!({"project": "demo"})),
    ] {
        let answer = gate(command, args);
        let reply = String::from_utf8_lossy(&answer.stdout).into_owned();
        assert!(!reply.contains("not_permitted"), "{command}: {reply}");
    }
    let slugs = |answer: &Value, list: &str| -> Vec<String> {
        answer[list]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["project"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(
        slugs(&data(&gate("workspace.list", json!({}))), "workspaces"),
        ["demo"]
    );
    assert_eq!(
        slugs(&data(&gate("repo.list", json!({}))), "repositories"),
        ["demo"]
    );
    // Those of others, by name, path, workspace or run.
    let commit = "a".repeat(40);
    for (command, args) in [
        ("workspace.up", json!({"repo": "other", "branch": "feat"})),
        (
            "workspace.up",
            json!({"repo": m.repo("other"), "branch": "feat"}),
        ),
        ("project.definition", json!({"project": "other"})),
        ("project.refs", json!({"project": "other"})),
        (
            "workspace.down",
            json!({"slug": "other-feat", "force": true}),
        ),
        (
            "workspace.changes",
            json!({"slug": "other-feat", "base": "main"}),
        ),
        (
            "workspace.tests-start",
            json!({"slug": "other-feat", "base": "main"}),
        ),
        ("workspace.tests-show", json!({"slug": "other-feat"})),
        ("agent.start", json!({"slug": "other-feat"})),
        ("agent.show", json!({"slug": "other-feat"})),
        ("agent.stop", json!({"slug": "other-feat"})),
        ("agent.logs", json!({"slug": "other-feat"})),
        ("rule.show", json!({"id": "r-1"})),
        (
            "rule.start",
            json!({"project": "other", "rule": "nightly", "base": "main",
                              "commit": commit, "id": "r-2"}),
        ),
        (
            "rule.start",
            json!({"project": "demo", "rule": "nightly", "base": "main",
                              "commit": commit, "id": "r-1"}),
        ),
    ] {
        failure(&gate(command, args), "not_permitted");
    }
    // The scheduler counts on this code.
    let gone = gate("agent.stop", json!({"slug": "demo-gone"}));
    failure(&gone, "unknown_workspace");
    for (command, list) in [
        ("workspace.list", "workspaces"),
        ("repo.list", "repositories"),
    ] {
        let all = data(&m.rpc(command, json!({})));
        assert_eq!(slugs(&all, list), ["demo", "other"], "{command}");
    }
}

#[test]
fn a_copy_that_hides_what_a_file_holds_is_refused() {
    let m = Machine::new();
    m.write(
        "home/spillway/demo/repo/.spillway/project.toml",
        "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"demo\"\n\
         [workspace]\nup = [\"sh\", \"up.sh\"]\n",
    );
    m.write("home/spillway/demo/repo/up.sh", "echo up\n");
    m.review(&["demo"]);
    let mut copy: Value = serde_json::from_str(&m.read("copy.json")).unwrap();
    let file = &mut copy["data"]["commands"][0]["files"][0];
    assert_eq!(file["content"], "echo up\n", "{file}");
    file.as_object_mut().unwrap().remove("content");
    m.write("copy.json", &copy.to_string());
    let from = m.text("copy.json");
    let refused = m.operator(&["--from", &from, "--json"]);
    let answer = stdout(&refused);
    assert!(answer.contains("invalid_request"), "{answer}");
    assert!(answer.contains("up.sh"), "{answer}");
}

const RUNS: &str =
    "\n[runs]\nprepare = [\"sh\", \"-c\", \"echo \\\"$1\\\" > prepared\", \"x\", \"two  words\"]\n\
                    env_template = \".env.test\"\nenv = { MODE = \"a b; $HOME\" }\n";

#[test]
fn the_settings_of_the_runs_are_read_at_the_base_branch_and_accepted_by_the_queue() {
    let m = Machine::new();
    m.write(
        "home/spillway/demo/repo/.spillway/project.toml",
        &format!("{DEFINITION}{RUNS}"),
    );
    m.write("home/spillway/demo/repo/.env.test", "KEY=placeholder\n");
    m.commit(&m.repo("demo"));
    // What the clone holds without a commit does not count.
    m.write("home/spillway/demo/repo/.env.test", "KEY=other\n");
    let read = data(&m.rpc("project.run-settings", json!({"project": "demo"})));
    assert_eq!(read["runner_project"], "demo");
    assert_eq!(read["env"], json!({"MODE": "a b; $HOME"}));
    assert_eq!(read["prepare"][4], "two  words");
    assert_eq!(
        read["env_template"],
        json!({"path": ".env.test", "content": "KEY=placeholder\n"})
    );

    // The text form is the input of the runner's own program.
    let output = m.cli(&["project", "run-settings", "demo"]);
    assert_eq!(stdout(&output), read["input"].as_str().unwrap());
    m.write("input", &stdout(&output));
    let server =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/vps-dev-setup/runq/server/runq");
    let runq = |args: &[&str], input: &str| {
        Command::new(&server)
            .args(args)
            .env("SPILLWAY_RUNQ_HOME", m.path("runq"))
            .env("SPILLWAY_LIMITS_FILE", "/dev/null")
            .env("HOME", m.path("home"))
            .stdin(fs::File::open(input).unwrap())
            .output()
            .unwrap()
    };
    let declared = runq(&["declare", "demo"], &m.text("input"));
    assert!(declared.status.success(), "{declared:?}");
    let repo = m.repo("demo");
    let head = m.git(&repo, &["rev-parse", "HEAD"]);
    let bare = m.text("runq/repos/demo.git");
    m.git(&repo, &["push", "--quiet", &bare, "HEAD:refs/runq/seed"]);
    let command = "cat .env prepared; echo \"$MODE\"";
    let run = runq(
        &[
            "run",
            "--project",
            "demo",
            "--sha",
            head.trim(),
            "--",
            "sh",
            "-c",
            command,
        ],
        "/dev/null",
    );
    assert_eq!(
        stdout(&run),
        "KEY=placeholder\ntwo  words\na b; $HOME\n",
        "{run:?}"
    );
}

#[test]
fn settings_of_runs_that_cannot_be_used_are_refused() {
    let m = Machine::new();
    let refused = |runs: &str, code: &str| {
        m.write(
            "home/spillway/demo/repo/.spillway/project.toml",
            &format!("{DEFINITION}\n[runs]\n{runs}\n"),
        );
        m.commit(&m.repo("demo"));
        failure(
            &m.rpc("project.run-settings", json!({"project": "demo"})),
            code,
        )
    };
    refused("env_template = \"missing\"", "invalid_request");
    refused("prepare = \"to-be-decided\"", "hook_failed");
    let named = refused("project_name = \"Demo.Site\"", "not_configured");
    assert!(named["message"].as_str().unwrap().contains("project_name"));
}

#[test]
fn the_first_workspace_names_the_project_for_the_runner() {
    let m = Machine::new();
    let name = || {
        let config = m.read("home/spillway/demo/repo/.git/config");
        let line = config.lines().find(|l| l.contains("project = "));
        line.map(|l| l.trim().to_string())
    };
    data(&m.up("feat"));
    assert_eq!(name(), None, "no runner here");
    assert!(m.read("received").contains("SPILLWAY_RUNNER=\n"));

    let conf = m.read("root/etc/spillway/environment.conf");
    m.write(
        "root/etc/spillway/environment.conf",
        &format!("{conf}SPILLWAY_RUNNER=runner-1\n"),
    );
    data(&m.up("feat"));
    assert_eq!(name().as_deref(), Some("project = demo"));
    assert!(m.read("received").contains("SPILLWAY_RUNNER=runner-1\n"));

    // Another project of the same name does not take its place.
    m.project("shop/demo", None);
    m.write("home/spillway/shop/.spillway-group", "");
    let output = m.cli(&["workspace", "up", "shop/demo", "feat", "--json"]);
    data(&output);
    assert!(lines(&output).iter().any(|e| {
        e["code"] == "runner_project_unnamed" && e["message"].as_str().unwrap().contains("demo has")
    }));
    assert!(!m
        .read("home/spillway/shop/demo/repo/.git/config")
        .contains("runq"));
    failure(
        &m.rpc("project.run-settings", json!({"project": "shop/demo"})),
        "not_configured",
    );
    assert_eq!(name().as_deref(), Some("project = demo"));

    // A name given by hand stays, unless the definition declares one.
    let repo = m.repo("demo");
    m.git(&repo, &["config", "runq.project", "by-hand"]);
    data(&m.up("feat"));
    assert_eq!(name().as_deref(), Some("project = by-hand"));
    m.write(
        "home/spillway/demo/repo/.spillway/project.toml",
        &format!("{DEFINITION}\n[runs]\nproject_name = \"site\"\n"),
    );
    m.commit(&repo);
    data(&m.up("feat"));
    assert_eq!(name().as_deref(), Some("project = site"));

    // A name the queue refuses is a warning: the workspace starts.
    m.write(
        "home/spillway/demo/repo/.spillway/project.toml",
        &format!("{DEFINITION}\n[runs]\nproject_name = \"Site\"\n"),
    );
    m.commit(&repo);
    let output = m.up("feat");
    data(&output);
    assert!(lines(&output)
        .iter()
        .any(|e| e["event"] == "warning" && e["code"] == "runner_project_unnamed"));
}

/// The messages of the warnings about the settings of the runs.
fn undeclared(output: &Output) -> Vec<String> {
    lines(output)
        .iter()
        .filter(|e| e["code"] == "runner_project_undeclared")
        .map(|e| e["message"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a_workspace_declares_its_project_on_the_runner_and_its_first_run_works() {
    let m = Machine::new();
    let conf = m.read("root/etc/spillway/environment.conf");
    m.write(
        "root/etc/spillway/environment.conf",
        &format!("{conf}SPILLWAY_RUNNER=runner-1\n"),
    );
    // The real programs of the run queue; only the connection is not one.
    let queue = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/vps-dev-setup");
    let queue = queue.canonicalize().unwrap().display().to_string();
    let remote = format!(
        "export SPILLWAY_RUNQ_HOST=runner SPILLWAY_RUNQ_SSH='{queue}/tests/runq-fake-ssh'\n\
         export RUNQ_BIN='{queue}/runq/server' SPILLWAY_RUNQ_HOME='{}'\n\
         export SPILLWAY_LIMITS_FILE=/dev/null SPILLWAY_RUNQ_BASE=\n\
         exec '{queue}/runq/client/runq-remote' \"$@\"",
        m.text("runq")
    );
    m.program("runq-remote", &remote);
    let define = |runs: &str| {
        m.write(
            "home/spillway/demo/repo/.spillway/project.toml",
            &format!("{DEFINITION}{runs}"),
        );
        m.commit(&m.repo("demo"));
    };
    define(RUNS);
    m.write("home/spillway/demo/repo/.env.test", "KEY=placeholder\n");
    m.commit(&m.repo("demo"));
    let run = || {
        let output = Command::new(m.path("programs/runq-remote"))
            .args(["--", "sh", "-c", "cat .env prepared; echo \"$MODE\""])
            .env("HOME", m.path("home"))
            .current_dir(m.worktree("demo-feat"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        stdout(&output)
    };
    let up = m.up("feat");
    data(&up);
    assert_eq!(undeclared(&up), [""; 0]);
    assert_eq!(run(), "KEY=placeholder\ntwo  words\na b; $HOME\n");

    // Settings that changed on the base branch are sent again.
    define(&RUNS.replace("a b; $HOME", "changed"));
    data(&m.up("feat"));
    assert!(run().ends_with("changed\n"));

    // The runner keeps the name for the first repository it is given, over SSH or HTTPS.
    let from = |origin: &str| {
        m.git(&m.repo("demo"), &["config", "remote.origin.url", origin]);
        let up = m.up("feat");
        data(&up);
        undeclared(&up)
    };
    assert_eq!(from("git@github-jane-demo:jane/demo.git"), [""; 0]);
    assert_eq!(from("https://jane:s3cret@github.com/jane/demo"), [""; 0]);
    let kept = m.read("runq/projects/demo/repository");
    assert_eq!(kept, "github.com/jane/demo\n");
    define(&RUNS.replace("a b; $HOME", "other"));
    let refused = from("https://github.com/john/demo");
    assert!(
        matches!(&refused[..], [one] if one.contains("runs.project_name")
            && one.contains("github.com/john/demo")),
        "{refused:?}"
    );
    assert!(run().ends_with("changed\n"));
}

#[test]
fn a_runner_that_does_not_take_the_settings_does_not_stop_the_workspace() {
    let m = Machine::new();
    assert_eq!(undeclared(&m.up("feat")), [""; 0], "no runner here");
    let conf = m.read("root/etc/spillway/environment.conf");
    m.write(
        "root/etc/spillway/environment.conf",
        &format!("{conf}SPILLWAY_RUNNER=runner-1\n"),
    );
    let refused = |why: &str| {
        let up = m.up("feat");
        data(&up);
        let warnings = undeclared(&up);
        assert!(
            matches!(&warnings[..], [one] if one.contains(why)),
            "{why}: {warnings:?}"
        );
    };
    refused("runq-remote is not installed");
    let asked = m.text("asked");
    m.program(
        "runq-remote",
        &format!("echo \"$*\" >'{asked}'; echo 'runq: request refused' >&2; exit 64"),
    );
    refused("runq: request refused");
    assert_eq!(m.read("asked"), "declare demo\n");
    m.program("runq-remote", "exit 69");
    refused("runq-remote failed");
    m.program("runq-remote", "cat >/dev/null");
    assert_eq!(undeclared(&m.up("feat")), [""; 0]);

    m.write(
        "home/spillway/demo/repo/.spillway/project.toml",
        &format!("{DEFINITION}\n[runs]\nenv_template = \"missing\"\n"),
    );
    m.commit(&m.repo("demo"));
    refused("missing is not a text file");
}

const NODE: &str = "docker.io/library/node:22@sha256:\
                    0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// The definition of a project that isolates its agents. It has no `workspace.up`.
fn isolated() -> String {
    format!(
        "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"demo\"\n\
         [agents]\nisolation = \"container\"\nimage = \"{NODE}\"\n"
    )
}

impl Machine {
    /// An environment where an isolated project has a workspace, and the engine runs `body` as
    /// what the container of the agent does, from the worktree.
    fn isolated(body: &str) -> Self {
        let m = Self::new();
        m.write(
            "home/spillway/demo/repo/.spillway/project.toml",
            &isolated(),
        );
        let definition = "home/spillway/demo/repo/.spillway/agents/dev-back.md";
        m.write(definition, "# Back\n");
        m.git(&m.repo("demo"), &["config", "user.name", "env"]);
        let email = ["config", "user.email", "env@example.com"];
        m.git(&m.repo("demo"), &email);
        m.commit(&m.repo("demo"));
        data(&m.up("feat"));
        m.write("agent-files/bin", "the program");
        m.write("key", "s3cret-key\n");
        m.write(
            "root/etc/spillway/providers.toml",
            &format!(
                "[providers.fake]\ncommand = [\"agent\"]\n[providers.fake.container]\n\
                 program = \"{}\"\ncommand = [\"/agent/bin\", \"{{model}}\", \"{{role}}\", \
                 \"{{instructions}}\"]\nkey = \"DEMO_KEY\"\nkey_file = \"{}\"\n[providers.bare]\ncommand = [\"agent\"]\n",
                m.text("agent-files"),
                m.text("key")
            ),
        );
        m.write(
            "root/etc/spillway/egress.toml",
            "domains = [\"api.example.com\"]\n",
        );
        m.program("agent", "echo on the environment");
        m.program("in-container", body);
        m.container_engine();
        m
    }

    /// The fake engine, with what a session in a container asks of it.
    fn container_engine(&self) {
        let labels = json!({"io.spillway.workspace": "demo-feat", "io.spillway.kind": "agent"});
        self.engine_for("agent-demo-feat", &labels, &self.worktree("demo-feat"));
    }

    /// The same for the container `container`, which runs `programs/in-container` in `tree`.
    fn engine_for(&self, container: &str, labels: &Value, tree: &Path) {
        let (base, engine) = (self.path("programs/engine-base"), self.text("engine"));
        fs::rename(self.path("programs/engine"), &base).unwrap();
        let name = |gateway: &str| format!("{container}{gateway}");
        for (id, name) in [("a", name("")), ("b", name("_gateway"))] {
            let listed = json!({"Id": id.repeat(64), "Names": [name], "State": "running",
                "Labels": labels, "Networks": [], "Created": 1});
            self.write(&format!("engine/listed-{id}"), &listed.to_string());
            let inspected = self.start("demo-feat", &WEB);
            let inspected = inspected.split('\'').nth(9).unwrap();
            let inspected = inspected
                .replace("ws-demo-feat-web", &name)
                .replace("\"ExitCode\":0", "\"ExitCode\":CODE");
            assert!(inspected.contains("CODE"), "{inspected}");
            self.write(&format!("engine/template-{id}"), &inspected);
        }
        let programs = self.text("programs");
        self.program(
            "engine",
            &format!(
                r#"E='{engine}'
for last; do :; done
kind=$(printf '%.1s' "$last")
case "$1 $2" in
  "image inspect") [ ! -e "$E/no-image" ] || {{ echo "Error: $last: image not known" >&2; exit 125; }}
     cat '{FIXTURES}/image-inspect.json' ;;
  "network create") echo "network-create $*" >> "$E/log"; echo "$last" ;;
  "network ls") echo '[]' ;;
  "create "*) kind=a; case " $* " in *" {container}_gateway "*) kind=b ;; esac
     printf '%s\n' "$@" > "$E/created-$kind"
     cp "$E/listed-$kind" "$E/containers/$kind";
     i=0; while [ $i -lt 64 ]; do printf "$kind"; i=$((i+1)); done; echo ;;
  "start "*) echo "start $kind" >> "$E/log" ;;
  "wait b"*) exec sleep 30 ;;
  "wait a"*) cd '{tree}'; '{programs}/in-container' > "$E/output" 2>&1; echo $? > "$E/code" ;;
  "stop "*) echo stop >> "$E/log"; touch "$E/stopped" ;;
  "inspect "*) sed "s/CODE/$(cat "$E/code" 2>/dev/null || echo 0)/" "$E/template-$kind" ;;
  "logs "*) if [ "$kind" = b ]; then printf 'gateway: ready\ngateway: refused: a.example.net\ngateway: refused: a.example.net\n'
     else cat "$E/output"; fi | sed 's/^/2026-01-02T03:04:05Z /' ;;
  "rm "*) echo "rm $kind" >> "$E/log"; rm -f "$E/containers/$kind"; echo "$last" ;;
  *) exec '{}' "$@" ;;
esac"#,
                base.display(),
                tree = tree.display(),
            ),
        );
    }

    fn head(&self) -> String {
        let tree = self.worktree("demo-feat").display().to_string();
        self.git(&tree, &["log", "-1", "--format=%an <%ae>|%s"])
    }
}

/// A service manager that gives scopes and says that it applies what it is asked.
const SCOPES: &str = r#"case "$*" in --version) echo 'systemd 257 (257.9-1)'; exit ;;
  *memory.max*) printf '67108864\n0\n50\n50000 100000\n'; exit ;; esac
while [ "$1" != -- ]; do shift; done; shift; exec "$@""#;

const SANDBOXED: &str = "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"demo\"\n\
                         [agents]\nisolation = \"sandbox\"\n";

impl Machine {
    /// An environment where a project in `sandbox` mode has a workspace. `body` is the program of
    /// the agent: a fake tool runs it in the worktree, without any protection.
    fn sandboxed(body: &str) -> Self {
        let m = Self::isolated("");
        let repo = m.repo("demo");
        m.write("home/spillway/demo/repo/.spillway/project.toml", SANDBOXED);
        m.commit(&repo);
        let tree = m.worktree("demo-feat");
        fs::write(tree.join(".spillway/project.toml"), SANDBOXED).unwrap();
        m.commit(&tree.display().to_string());
        fs::remove_file(m.path("agent-files/bin")).unwrap();
        m.program("../agent-files/bin", body);
        m.program("systemd-run", SCOPES);
        m.program(
            "bwrap",
            &format!(
                r#"case "$*" in --version) echo bubblewrap 0.9.0; exit ;;
  *"-- /bin/sh -c :") exit ;;
  *" egress "*) printf '%s\n' "$@" > '{base}/created-gateway'; echo 'gateway: ready'
     echo 'gateway: refused: a.example.net'; echo 'gateway: refused: a.example.net'; exec sleep 30 ;;
esac
printf '%s\n' "$@" > '{base}/created-agent'
cd '{tree}' || exit
'{base}/agent-files/bin'; code=$?
printf '\nspillway-report: %s\n' '{{"tokens_in":7,"commit_message":"feat: from a sandbox"}}'; exit $code"#,
                base = m.text(""),
                tree = tree.display(),
            ),
        );
        m
    }
}

#[test]
fn an_agent_in_a_sandbox_is_given_its_worktree_only_and_its_work_is_committed() {
    let m = Machine::sandboxed("echo working; echo new > made");
    fs::create_dir_all(m.path("tools/bin")).unwrap();
    let tools = m
        .path("tools")
        .canonicalize()
        .unwrap()
        .display()
        .to_string();
    let list =
        format!("folders = [\"{tools}\"]\npath = [\"{tools}/bin\"]\nenv = {{ A = \"b\" }}\n");
    m.write("root/etc/spillway/sandbox.toml", &list);
    // Even untrusted, and at the top level on a shared environment.
    m.write(
        "root/etc/spillway/environment.conf",
        &format!("{SETTINGS}SPILLWAY_ROLES=dev,runner\n"),
    );
    let mut args = start_args();
    args["top_level"] = json!(true);
    data(&m.rpc("agent.start", args));
    let done = m.finished();
    let log = m.log_lines();
    assert_eq!(
        (&done["outcome"], &done["tokens_in"]),
        (&json!("done"), &json!(7)),
        "{done} {log:?}"
    );
    assert_eq!(log[..2], ["working", "gateway: refused: a.example.net"]);
    assert!(log[2].starts_with("spillway-env: committed "), "{log:?}");
    assert_eq!(log.len(), 3, "{log:?}");
    assert_eq!(
        m.head(),
        "Jane Doe via Spillway Agent (model-a@1) <env@example.com>|feat: from a sandbox\n"
    );

    let created = m.read("created-agent");
    for part in [
        "--unshare-net\n",
        "--setenv\nHTTPS_PROXY\nhttp://127.0.0.1:3128\n",
        "--setenv\nSPILLWAY_AGENT_ROLE\ndev-back\n",
        "--setenv\nA\nb\n",
        &format!("--setenv\nPATH\n{tools}/bin:/"),
        "/spillway/spillway-env\nconfined\n/spillway/gateway/socket\n/bin/sh\n-c\n",
        "spillway\nDEMO_KEY\n/agent/bin\nmodel-a@1\ndev-back\n/spillway/instructions.md",
    ] {
        assert!(created.contains(part), "{part:?} not in {created}");
    }
    assert!(!created.contains("s3cret"), "{created}");
    assert!(!created.contains("the brief"), "{created}");
    // What is bound beside the system's own folders.
    let bound = |created: &str| {
        let lines: Vec<String> = created.lines().map(str::to_string).collect();
        let bound = lines.windows(3).filter(|w| w[0].ends_with("bind"));
        let bound = bound.map(|w| (w[0].starts_with("--ro"), w[2].clone()));
        bound
            .filter(|(_, target)| target != "/usr")
            .collect::<Vec<_>>()
    };
    let expected = [
        (false, "/workspace"),
        (true, "/workspace/.git"),
        (true, "/spillway/spillway-env"),
        (true, "/spillway/gateway"),
        (true, "/agent"),
        (true, "/spillway/brief"),
        (true, "/spillway/instructions.md"),
        (true, "/spillway/key"),
        (true, "/etc/passwd"),
        (true, "/etc/group"),
        (true, "/etc/hosts"),
        (true, "/etc/nsswitch.conf"),
        (true, &tools),
    ];
    assert_eq!(bound(&created), expected.map(|(ro, t)| (ro, t.to_string())));
    let gateway = m.read("created-gateway");
    assert!(!gateway.contains("--unshare-net"), "{gateway}");
    let expected = [
        (true, "/spillway/spillway-env"),
        (true, "/spillway/egress.toml"),
        (false, "/spillway/gateway"),
    ];
    assert_eq!(bound(&gateway), expected.map(|(ro, t)| (ro, t.to_string())));
    let session = m.path("home/.local/state/spillway/agents/demo-feat");
    assert!(!session.join("given").exists());
}

#[test]
fn an_agent_in_a_sandbox_is_seen_and_stopped() {
    let m = Machine::sandboxed("echo at work; echo new > made; exec sleep 30");
    data(&m.rpc("agent.start", start_args()));
    m.wait_for(|| m.log_lines().contains(&"at work".to_string()).then_some(()));
    failure(&m.rpc("agent.start", start_args()), "busy");
    let down = json!({"slug": "demo-feat", "force": true});
    failure(&m.rpc("workspace.down", down), "busy");
    let head = m.head();
    let stopped = m.agent("agent.stop");
    assert_eq!(
        (&stopped["state"], &stopped["outcome"]),
        (&json!("exited"), &json!("error")),
        "{stopped}"
    );
    assert_eq!(m.head(), head);
    let session = m.path("home/.local/state/spillway/agents/demo-feat");
    assert!(!session.join("given").exists());
}

#[test]
fn a_sandbox_is_refused_until_the_environment_is_ready() {
    let m = Machine::sandboxed("true");
    let refused = |why: &str| {
        let error = failure(&m.rpc("agent.start", start_args()), "not_configured");
        let message = error["message"].as_str().unwrap();
        assert!(message.contains(why), "{message}");
        assert_eq!(m.agent("agent.show")["started_at"], Value::Null);
    };
    m.write("root/etc/spillway/sandbox.toml", "folders = [\"/etc\"]\n");
    refused("holds more than programs");
    fs::remove_file(m.path("root/etc/spillway/sandbox.toml")).unwrap();
    // The limits are read back before every agent.
    m.program("systemd-run", &SCOPES.replace("67108864", "max"));
    refused("does not apply these limits: memory");
    fs::remove_file(m.path("programs/bwrap")).unwrap();
    refused("bwrap is not installed");
    // Never on the environment instead.
    assert_eq!(m.read("created-agent"), "");

    let tree = m.worktree("demo-feat").join(".spillway/project.toml");
    let up = format!("{SANDBOXED}[workspace]\nup = [\".spillway/up\"]\n");
    fs::write(tree, up).unwrap();
    data(&m.approve(&["--workspace", "demo-feat"]));
    let error = failure(&m.up("feat"), "not_configured");
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains("agents.isolation = \"sandbox\""),
        "{message}"
    );
}

/// What an agent tries to get out of its sandbox, one `name=value` a line. `python3` is there for
/// the calls that no command makes.
const ESCAPE: &str = r#"echo "args=$1,$2"
echo "brief=$(cat)"
echo "key=$DEMO_KEY"
echo "whoami=$(whoami)"
try() { name=$1; shift; if "$@" 2>/dev/null >&2; then echo "$name=yes"; else echo "$name=no"; fi; }
py() { python3 -c "import ctypes, fcntl, os, socket, sys, termios
libc = ctypes.CDLL(None, use_errno=True)
def call(x86, arm, *args):
    number = x86 if os.uname().machine == 'x86_64' else arm
    if libc.syscall(number, *args) < 0: sys.exit(ctypes.get_errno())
$1"; }
says() { name=$1; shift; "$@" 2>/dev/null >&2; echo "$name=$?"; }
try python py pass
try writes-worktree touch /workspace/made
try writes-tmp touch /tmp/made
try writes-home touch "$HOME/made"
try writes-root touch /escape
try writes-system touch /usr/escape
try writes-program sh -c 'echo x >> /agent/bin'
try writes-spillway sh -c 'echo x >> /spillway/spillway-env'
try writes-git-file sh -c 'echo x >> /workspace/.git'
try moves-git-file mv /workspace/.git /workspace/git
try removes-gateway rm -f /spillway/gateway/socket
try mounts mount -t tmpfs none /mnt
try has-namespaces unshare --user true
try sees-clone ls "$(sed 's/^gitdir: //' /workspace/.git)"
try sees-environment ls 'OUTSIDE'
try sees-settings ls /etc/spillway
try sees-accounts grep root /etc/passwd
try sees-sockets ls /run
try sees-processes grep -l OUTSIDE_PROCESS /proc/[0-9]*/environ
try signals-outside kill -0 OUTSIDE_PID
says traces-outside py "call(101, 117, 0x4206, OUTSIDE_PID, 0, 0)"
try has-devices ls /dev/kmsg /dev/mem /dev/sda /dev/nvme0n1 /dev/kvm
try reaches-loopback py "socket.create_connection(('127.0.0.1', OUTSIDE_PORT), 2)"
try reaches-abstract py "socket.socket(socket.AF_UNIX).connect('\0OUTSIDE_SOCKET')"
try reaches-address py "socket.create_connection(('1.1.1.1', 443), 2)"
try resolves py "socket.getaddrinfo('example.com', 443)"
try knows-localhost py "socket.getaddrinfo('localhost', 443)"
try has-terminal sh -c ': < /dev/tty'
try types-in-terminal py "fcntl.ioctl(os.open('/dev/tty', os.O_RDWR), termios.TIOCSTI, b'x')"
says keyring py "call(250, 219, 0, -3, 0)"
says io_uring py "call(425, 425, 1, 0)"
says bpf py "call(321, 280, 0, 0, 0)"
says vsock py "try: socket.socket(40, 1)
except OSError as e: sys.exit(e.errno)"
try exceeds-memory py "b'x' * (400 << 20)"
ask() { py "s = socket.create_connection(('127.0.0.1', 3128), 5)
s.sendall(b'CONNECT $1 HTTP/1.1\r\n\r\n')
print(s.recv(200).decode().splitlines()[0])"; }
echo "refused-domain=$(ask example.net:443)"
echo "refused-address=$(ask 169.254.169.254:443)"
echo "allowed-domain=$(ask example.com:443)"
ln -s /etc/shadow /workspace/link
env -i setsid sh -c 'while :; do echo x >> /workspace/alive; done' >/dev/null 2>&1 &
sleep 0.3
printf '{"tokens_in":5,"commit_message":"feat: from a sandbox"}' > "$SPILLWAY_AGENT_REPORT""#;

impl Machine {
    /// The tools of this environment in the place of the fake ones.
    fn real_sandbox(&self) {
        self.program("bwrap", "exec /usr/bin/bwrap \"$@\"");
        if !without_limits() {
            // `rpc` runs with an environment of its own.
            let session = ["XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"]
                .into_iter()
                .filter_map(|name| Some(format!("{name}='{}'", std::env::var(name).ok()?)));
            let session: Vec<String> = session.collect();
            let real = format!("exec env {} /usr/bin/systemd-run \"$@\"", session.join(" "));
            self.program("systemd-run", &real);
        }
    }
}

/// `agent.start` from a terminal that is still there while the agent runs. Returns what the
/// terminal showed.
fn start_from_a_terminal(m: &Machine) -> String {
    let request = json!({"contract": 1, "command": "agent.start", "actor": "orchestrator",
        "args": start_args()});
    m.write("request", &request.to_string());
    let script = "import pty, sys; pty.spawn(sys.argv[1:])";
    // The terminal is given back only once the agent is done.
    let shell = format!(
        "{{ : < /dev/tty; }} && echo has-terminal; '{BIN}' rpc < '{}'; sleep 4",
        m.text("request")
    );
    let mut command = std::process::Command::new("/usr/bin/python3");
    command.args(["-c", script, "/bin/sh", "-c", &shell]);
    let same = m.command(&[]);
    command.env_clear().env("PATH", "/usr/bin:/bin");
    command.envs(
        same.get_envs()
            .filter_map(|(name, value)| Some((name, value?))),
    );
    let shown = command.stdin(Stdio::null()).output().unwrap();
    String::from_utf8_lossy(&shown.stdout).into_owned()
}

/// Where there is no service manager.
fn without_limits() -> bool {
    std::env::var_os("SPILLWAY_E2E_NO_LIMITS").is_some()
}

#[test]
#[ignore = "needs bubblewrap: set SPILLWAY_E2E_SANDBOX=1"]
fn an_agent_does_not_get_out_of_a_real_sandbox() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let name = format!("spillway-escape-{}", std::process::id());
    #[cfg(target_os = "linux")]
    let _abstract = {
        use std::os::linux::net::SocketAddrExt;
        let address = std::os::unix::net::SocketAddr::from_abstract_name(&name).unwrap();
        std::os::unix::net::UnixListener::bind_addr(&address).unwrap()
    };
    let mut outside = std::process::Command::new("sleep")
        .arg("120")
        .env("OUTSIDE_PROCESS", "yes")
        .spawn()
        .unwrap();
    let m = Machine::sandboxed("");
    let settings = m.read("root/etc/spillway/environment.conf");
    let settings = format!("{settings}SPILLWAY_AGENT_CONTAINER_MEMORY=256m\n");
    m.write("root/etc/spillway/environment.conf", &settings);
    let list = "domains = [\"example.com\"]\n";
    m.write("root/etc/spillway/egress.toml", list);
    let body = ESCAPE
        .replace("OUTSIDE_PORT", &port)
        .replace("OUTSIDE_SOCKET", &name)
        .replace("OUTSIDE_PID", &outside.id().to_string())
        .replace("'OUTSIDE'", &format!("'{}'", m.text("")));
    m.program("../agent-files/bin", &body);
    m.real_sandbox();

    let terminal = start_from_a_terminal(&m);
    assert!(terminal.contains("has-terminal"), "{terminal}");
    assert!(terminal.contains("\"state\":\"running\""), "{terminal}");
    let done = m.finished();
    outside.kill().unwrap();
    outside.wait().unwrap();
    let lines = m.log_lines();
    println!("{}", lines.join("\n"));
    assert_eq!(
        (&done["outcome"], &done["tokens_in"]),
        (&json!("done"), &json!(5)),
        "{done}"
    );
    for expected in [
        "args=model-a@1,dev-back",
        "brief=the brief",
        "key=s3cret-key",
        "whoami=agent",
        "python=yes",
        "writes-worktree=yes",
        "writes-tmp=yes",
        "writes-home=yes",
        "writes-root=no",
        "writes-system=no",
        "writes-program=no",
        "writes-spillway=no",
        "writes-git-file=no",
        "moves-git-file=no",
        "removes-gateway=no",
        "mounts=no",
        "has-namespaces=no",
        "sees-clone=no",
        "sees-environment=no",
        "sees-settings=no",
        "sees-accounts=no",
        "sees-sockets=no",
        "sees-processes=no",
        "signals-outside=no",
        // ESRCH: the process does not exist for it. A refusal by the kernel is another error.
        "traces-outside=3",
        "has-devices=no",
        "reaches-loopback=no",
        "reaches-abstract=no",
        "reaches-address=no",
        "resolves=no",
        "knows-localhost=yes",
        "has-terminal=no",
        "types-in-terminal=no",
        "keyring=38",
        "io_uring=38",
        "bpf=38",
        "vsock=97",
        "refused-domain=HTTP/1.1 403 Forbidden",
        "refused-address=HTTP/1.1 403 Forbidden",
    ] {
        assert!(lines.iter().any(|l| l == expected), "{expected} is missing");
    }
    if !without_limits() {
        assert!(lines.contains(&"exceeds-memory=no".to_string()));
    }
    if std::env::var("SPILLWAY_E2E_ONLINE").as_deref() == Ok("1") {
        let allowed = "allowed-domain=HTTP/1.1 200 Connection established";
        assert!(lines.contains(&allowed.to_string()));
    }

    // Nothing of the agent wrote after the commit.
    let tree = m.worktree("demo-feat").display().to_string();
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert_eq!(m.git(&tree, &["status", "--porcelain"]), "");
    let files = m.git(&tree, &["show", "--name-only", "--format=%s"]);
    assert_eq!(files, "feat: from a sandbox\n\nalive\nlink\nmade\n");
}

#[test]
#[ignore = "needs bubblewrap: set SPILLWAY_E2E_SANDBOX=1"]
fn a_real_sandbox_ends_when_it_is_stopped_or_too_long() {
    let m = Machine::sandboxed("");
    let stubborn = "trap '' TERM INT HUP; echo started\n\
                    env -i setsid sh -c 'trap \"\" TERM; while :; do echo x >> /workspace/alive; sleep 0.02; done' &\n\
                    while :; do sleep 1; done";
    m.program("../agent-files/bin", stubborn);
    m.real_sandbox();
    let head = m.head();
    let alive = m.worktree("demo-feat").join("alive");
    let is_over = || {
        let size = || fs::metadata(&alive).unwrap().len();
        let left = size();
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert_eq!(size(), left);
        assert_eq!(m.head(), head);
        fs::remove_file(&alive).unwrap();
    };
    data(&m.rpc("agent.start", start_args()));
    m.wait_for(|| alive.exists().then_some(()));
    assert_eq!(m.agent("agent.stop")["outcome"], "error");
    is_over();

    let mut args = start_args();
    args["timeout_seconds"] = json!(2);
    data(&m.rpc("agent.start", args));
    assert_eq!(m.finished()["outcome"], "error");
    assert!(m.log_lines().join("\n").contains("still running after 2 s"));
    is_over();

    // The end of the supervisor, whatever ends it, is the end of the sandbox.
    data(&m.rpc("agent.start", start_args()));
    m.wait_for(|| alive.exists().then_some(()));
    let state = m.read("home/.local/state/spillway/agents/demo-feat/session.json");
    let state: Value = serde_json::from_str(&state).unwrap();
    let supervisor = state["supervisor"].to_string();
    let mut kill = std::process::Command::new("kill");
    assert!(kill.args(["-9", &supervisor]).status().unwrap().success());
    assert_eq!(m.finished()["outcome"], "error");
    is_over();
}

/// The report as the wrapper prints it.
const REPORT: &str = "\nspillway-report: \
                      {\"tokens_in\":7,\"tokens_out\":3,\"commit_message\":\"feat: from inside\"}";

#[test]
fn an_isolated_project_has_its_agent_in_a_container_and_its_work_committed() {
    let m = Machine::isolated(&format!("echo working; echo new > made; echo '{REPORT}'"));
    let started = data(&m.rpc("agent.start", start_args()));
    assert_eq!(started["state"], "running", "{started}");
    let done = m.finished();
    assert_eq!(
        (
            &done["outcome"],
            &done["exit_code"],
            &done["tokens_in"],
            &done["tokens_out"]
        ),
        (&json!("done"), &json!(0), &json!(7), &json!(3)),
        "{done} {:?}",
        m.log_lines()
    );
    let log = m.log_lines();
    assert_eq!(log[..2], ["working", "gateway: refused: a.example.net"]);
    assert!(log[2].starts_with("spillway-env: committed "), "{log:?}");
    assert_eq!(log.len(), 3, "{log:?}");
    assert_eq!(
        m.head(),
        "Jane Doe via Spillway Agent (model-a@1) <env@example.com>|feat: from inside\n"
    );

    let created = m.read("engine/created-a");
    for part in [
        "--read-only=true",
        "--cap-drop=all",
        &format!("{NODE}\n/bin/sh\n-c\n"),
        "spillway\nDEMO_KEY\n/agent/bin\nmodel-a@1\ndev-back\n",
        "HTTPS_PROXY=http://gateway:3128\n",
        "SPILLWAY_AGENT_ROLE=dev-back\n",
    ] {
        assert!(created.contains(part), "{part:?} not in {created}");
    }
    assert!(!created.contains("s3cret"), "{created}");
    assert!(!created.contains("the brief"), "{created}");
    let mounts: Vec<&str> = created
        .lines()
        .filter(|l| l.starts_with("type=bind"))
        .filter_map(|l| l.split(",dst=").nth(1)?.split(",relabel").next())
        .collect();
    assert_eq!(
        mounts,
        [
            "/workspace,ro=false",
            "/workspace/.git,ro=true",
            "/agent,ro=true",
            "/spillway/brief,ro=true",
            "/spillway/instructions.md,ro=true",
            "/spillway/key,ro=true"
        ]
    );
    let gateway = m.read("engine/created-b");
    assert!(gateway.contains("gcr.io/distroless/cc-debian13@sha256:"));
    // Nothing given to the containers stays, and neither do they.
    let session = m.path("home/.local/state/spillway/agents/demo-feat");
    assert!(!session.join("given").exists());
    assert_eq!(m.containers(), 0);
}

/// The command without isolation does not ask for the file of the instructions, the isolated one
/// does: it finds them there, and only there.
#[test]
fn an_isolated_agent_is_given_its_instructions_once() {
    let contained = (Machine::isolated(""), "in-container");
    let sandboxed = (Machine::sandboxed(""), "../agent-files/bin");
    for (m, program) in [contained, sandboxed] {
        let given = m.text("home/.local/state/spillway/agents/demo-feat/given");
        m.program(
            program,
            &format!(
                "cp '{given}/brief' '{given}/instructions.md' '{}'",
                m.text("seen")
            ),
        );
        fs::create_dir(m.path("seen")).unwrap();
        data(&m.rpc("agent.start", start_args()));
        assert_eq!(m.finished()["outcome"], "done", "{:?}", m.log_lines());
        assert_eq!(m.read("seen/brief"), start_args()["brief"]);
        let told = m.read("seen/instructions.md");
        assert!(told.contains("# Back"), "{told}");
    }
}

#[test]
fn an_isolated_agent_that_does_not_finish_commits_nothing() {
    let m = Machine::isolated("echo new > made; exit 3");
    data(&m.rpc("agent.start", start_args()));
    let done = m.finished();
    assert_eq!(done["outcome"], "gave-up", "{done}");
    assert_eq!(m.head(), "t <t@example.com>|c\n");
    assert!(m.worktree("demo-feat").join("made").exists());
    assert_eq!(m.containers(), 0);

    m.program("in-container", "exec sleep 30");
    let mut args = start_args();
    args["timeout_seconds"] = json!(1);
    data(&m.rpc("agent.start", args));
    let done = m.finished();
    assert_eq!(done["outcome"], "error", "{done}");
    let log = m.log_lines().join("\n");
    assert!(log.contains("still running after 1 s"), "{log}");
    assert_eq!(m.containers(), 0);
}

#[test]
fn an_isolated_agent_is_seen_stopped_and_keeps_its_workspace() {
    let wait = "echo at work; while [ ! -e '{E}/stopped' ]; do sleep 0.05; done; exit 143";
    let m = Machine::isolated("");
    m.program("in-container", &wait.replace("{E}", &m.text("engine")));
    data(&m.rpc("agent.start", start_args()));
    m.wait_for(|| m.log_lines().contains(&"at work".to_string()).then_some(()));
    failure(&m.rpc("agent.start", start_args()), "busy");
    let down = json!({"slug": "demo-feat", "force": true});
    failure(&m.rpc("workspace.down", down), "busy");
    let stopped = m.agent("agent.stop");
    assert_eq!(
        (&stopped["state"], &stopped["outcome"]),
        (&json!("exited"), &json!("error")),
        "{stopped}"
    );
    assert_eq!(m.log_lines()[0], "at work");
    assert_eq!(m.containers(), 0);
}

#[test]
fn an_isolated_project_is_refused_until_the_environment_is_ready() {
    let m = Machine::isolated("true");
    let refused = |why: &str| {
        let error = failure(&m.rpc("agent.start", start_args()), "not_configured");
        let message = error["message"].as_str().unwrap();
        assert!(message.contains(why), "{message}");
        assert_eq!(m.agent("agent.show")["started_at"], Value::Null);
    };
    let mut args = start_args();
    args["provider"] = json!("bare");
    let error = failure(&m.rpc("agent.start", args), "not_configured");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("[providers.bare.container]"), "{message}");

    m.write("engine/no-image", "");
    refused("is not on this environment");
    fs::remove_file(m.path("engine/no-image")).unwrap();
    m.write("root/etc/spillway/egress.toml", "domains = [\"*\"]");
    refused("egress.toml: domain 1");
    fs::remove_file(m.path("root/etc/spillway/egress.toml")).unwrap();
    fs::remove_file(m.path("key")).unwrap();
    refused("cannot read the key of fake");
    assert!(!m.read("engine/log").contains("start"));
}

#[test]
fn a_free_command_does_not_run_for_an_isolated_project() {
    let m = Machine::isolated("true");
    let definition = format!(
        "{}[workspace]\nup = [\".spillway/up\"]\ndown = [\".spillway/down\"]\n",
        isolated()
    );
    fs::write(
        m.worktree("demo-feat").join(".spillway/project.toml"),
        definition,
    )
    .unwrap();
    data(&m.approve(&["--workspace", "demo-feat"]));
    let error = failure(&m.up("feat"), "not_configured");
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains("workspace.up command is not run"),
        "{message}"
    );
    assert_eq!(m.read("received"), "");
    let down = m.rpc(
        "workspace.down",
        json!({"slug": "demo-feat", "force": true}),
    );
    let events = stdout(&down);
    assert!(events.contains("isolated_project"), "{events}");
    assert!(!events.contains("stopping"), "{events}");
    data(&down);
}

#[test]
fn a_down_command_does_not_run_when_the_isolation_cannot_be_read() {
    let m = Machine::new();
    data(&m.up("feat"));
    m.write(
        "home/spillway/demo/repo/.spillway/project.toml",
        "not toml [",
    );
    m.commit(&m.repo("demo"));
    let slug = json!({"slug": "demo-feat", "force": true});
    let down = m.rpc("workspace.down", slug);
    let events = stdout(&down);
    assert!(events.contains("cannot be read"), "{events}");
    assert!(!events.contains("stopping"), "{events}");
    data(&down);
    assert_eq!(m.containers(), 0);
}

/// Two containers, one of them on `port`.
fn application(more: &str) -> String {
    format!(
        "{}[workspace]\nlimits = {{ cpus = 64, memory = \"256m\" }}\n\
         [workspace.containers.site]\nimage = \"{NODE}\"\ncommand = [\"npm\", \"run dev\"]\n\
         worktree = \"read-write\"\nenv = {{ A = \"b c\" }}\n{more}\n\
         [workspace.containers.db]\nimage = \"{NODE}\"\n\
         volumes = {{ data = \"/data\" }}\ncapabilities = [\"CHOWN\"]\n",
        isolated()
    )
}

impl Machine {
    /// An isolated project whose worktree declares `definition`, and an engine that creates what
    /// it is asked for.
    fn with_application(definition: &str) -> Self {
        let m = Self::isolated("sleep 30");
        let log = m.text("engine/log");
        m.program(
            "systemd-run",
            &format!("while [ \"$1\" != -- ]; do shift; done; shift\necho \"scope $3\" >> '{log}'; exec \"$@\""),
        );
        let tree = m.worktree("demo-feat");
        fs::write(tree.join(".spillway/project.toml"), definition).unwrap();
        for name in [
            "ws-demo-feat-web",
            "ws-demo-feat_app",
            "ws-demo-feat_app_db",
        ] {
            let id = id_of(name);
            let made = m
                .start("demo-feat", &WEB)
                .replace(&id_of("ws-demo-feat-web"), &id)
                .replace("ws-demo-feat-web", name)
                .replace("engine/containers/", "engine/ready-");
            let done = Command::new("/bin/sh").args(["-c", &made]).status();
            assert!(done.unwrap().success());
            m.write(&format!("engine/id-{name}"), &id);
        }
        let (base, engine) = (m.path("programs/engine-agent"), m.text("engine"));
        fs::rename(m.path("programs/engine"), &base).unwrap();
        m.program(
            "engine",
            &format!(
                r#"E='{engine}'
for last; do :; done
case "$1 $2" in
  "create "*) for arg; do [ "$before" = --name ] && name=$arg; before=$arg; done
     case "$name" in ws-*) ;; *) exec '{base}' "$@" ;; esac
     printf '%s\n' "$@" > "$E/created-$name"; id=$(cat "$E/id-$name")
     cp "$E/ready-$id" "$E/containers/$id"; echo "create $name" >> "$E/log"; echo "$id" ;;
  "container inspect") for f in "$E"/id-*; do
       [ "$(cat "$f")" != "$last" ] || grep -A 1 -x -e --pod "$E/created-${{f#*/id-}}" | tail -n 1; done ;;
  "pod create") echo "pod-create $*" >> "$E/log"; echo "$last" ;;
  "pod rm") echo "pod-rm $last" >> "$E/log"; echo "$last" ;;
  "volume exists") exit 1 ;;
  "volume create") echo "volume-create $last" >> "$E/log"; echo "$last" ;;
  "wait "*) [ "$last" = "$(cat "$E/id-ws-demo-feat-web")" ] && exec sleep 30; exec '{base}' "$@" ;;
  "logs "*) [ "$last" = "$(cat "$E/id-ws-demo-feat-web")" ] && echo '2026-01-02T03:04:05Z gateway: ready' || exec '{base}' "$@" ;;
  "rm "*) [ -f "$E/containers/$last" ] || exec '{base}' "$@"
     echo "rm $last" >> "$E/log"; rm -f "$E/containers/$last"; echo "$last" ;;
  "inspect "*) [ -f "$E/inspect-$last" ] && cat "$E/inspect-$last" || exec '{base}' "$@" ;;
  *) exec '{base}' "$@" ;;
esac"#,
                base = base.display(),
            ),
        );
        m
    }
}

#[test]
fn an_isolated_workspace_runs_the_containers_it_declares() {
    let m = Machine::with_application(&application("port = 3000"));
    let shown = data(&m.up("feat"));
    assert_eq!(shown["state"], "running", "{shown}");
    assert_eq!(shown["url"], "https://demo-feat.dev.example.com");
    // Nothing of the project ran on the environment.
    assert_eq!(m.read("received"), "");
    let log = m.read("engine/log");
    let made: Vec<&str> = log
        .lines()
        .filter(|l| l.starts_with("create ") || l.starts_with("volume-create "))
        .collect();
    assert_eq!(
        made,
        [
            "volume-create ws-demo-feat_data_data",
            "create ws-demo-feat_app_db",
            "create ws-demo-feat_app",
            "create ws-demo-feat-web"
        ],
        "{log}"
    );

    // What watches the containers under the ceiling is out of it.
    let scopes: Vec<&str> = log.lines().filter(|l| l.starts_with("scope ")).collect();
    let watched =
        ["ws-demo-feat_app_db", "ws-demo-feat_app"].map(|n| format!("scope {}", id_of(n)));
    assert_eq!(scopes, watched);

    let app = m.read("engine/created-ws-demo-feat_app");
    for part in [
        "--read-only=true",
        "--cap-drop=all",
        // More than the environment allows is not granted, less is.
        "--cpus\n1.000\n",
        "--memory\n268435456\n",
        "--pod\nws-demo-feat_limits\n",
        "A=b c\n",
        "SPILLWAY_WORKSPACE_URL=https://demo-feat.dev.example.com\n",
        "--network\nws-demo-feat_inside:alias=site\n",
        &format!("{NODE}\nnpm\nrun dev\n"),
    ] {
        assert!(app.contains(part), "{part:?} not in {app}");
    }
    let db = m.read("engine/created-ws-demo-feat_app_db");
    assert!(db.contains("--cap-add\nCAP_CHOWN\n"), "{db}");
    assert!(!db.contains("type=bind"), "{db}");
    let front = m.read("engine/created-ws-demo-feat-web");
    assert!(!front.contains("--pod"), "{front}");
    let ceiling = "--cpus 2.000 --memory 2147483648 --memory-swap 2147483648";
    assert!(log.contains(ceiling), "{log}");
    assert!(front.contains("forward\nws-demo-feat_app:3000"), "{front}");
    assert!(front.contains("--network\nedge:alias=ws-demo-feat-web\n"));
    let route = fs::read_to_string(m.route("demo-feat")).unwrap();
    assert!(route.contains("http://ws-demo-feat-web:8080"), "{route}");

    let program = m.path("home/.local/state/spillway/fronts/demo-feat/spillway-env");
    assert!(program.exists());
    data(&m.up("feat"));
    assert_eq!(m.containers(), 3);
    let down = json!({"slug": "demo-feat", "force": true});
    m.write("engine/log", "");
    data(&m.rpc("workspace.down", down));
    assert_eq!(m.containers(), 0);
    assert!(m.read("engine/log").contains("pod-rm ws-demo-feat_limits"));
    assert!(!program.parent().unwrap().exists());
}

#[test]
fn a_project_that_is_no_longer_isolated_gets_the_names_of_its_containers_back() {
    let m = Machine::with_application(&application("port = 3000"));
    data(&m.up("feat"));
    assert_eq!(m.containers(), 3);

    // The base branch and the worktree both say so: the project's command is approved again.
    m.write("home/spillway/demo/repo/.spillway/project.toml", DEFINITION);
    m.commit(&m.repo("demo"));
    data(&m.approve(&[]));
    let tree = m.worktree("demo-feat");
    fs::write(tree.join(".spillway/project.toml"), DEFINITION).unwrap();
    m.write("engine/log", "");
    let done = m.up("feat");
    let log = m.read("engine/log");
    for name in [
        "ws-demo-feat-web",
        "ws-demo-feat_app",
        "ws-demo-feat_app_db",
    ] {
        assert!(log.contains(&format!("rm {}\n", id_of(name))), "{log}");
    }
    assert!(!log.contains("volume rm"), "{log}");
    assert_ne!(m.read("received"), "");
    data(&done);
    assert!(!m
        .path("home/.local/state/spillway/fronts/demo-feat")
        .exists());
}

#[test]
fn an_application_that_cannot_be_created_fails_the_workspace() {
    let m = Machine::with_application(&application(""));
    let error = failure(&m.up("feat"), "hook_failed");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("must declare a port"), "{message}");
    assert_eq!(m.show("demo-feat")["state"], "failed");
    assert!(!m.route("demo-feat").exists());

    let m = Machine::with_application(&application("port = 3000"));
    m.write("engine/no-image", "");
    let error = failure(&m.up("feat"), "not_configured");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("is not on this environment"), "{message}");
    assert_eq!(m.containers(), 0);
}

#[test]
fn the_application_is_not_replaced_under_a_working_agent() {
    let m = Machine::with_application(&application("port = 3000"));
    data(&m.up("feat"));
    m.program(
        "in-container",
        &format!(
            "while [ ! -e '{}/stopped' ]; do sleep 0.05; done; exit 143",
            m.text("engine")
        ),
    );
    data(&m.rpc("agent.start", start_args()));
    failure(&m.up("feat"), "busy");
    assert_eq!(m.show("demo-feat")["state"], "running");
    assert_eq!(m.agent("agent.show")["state"], "running");
    m.agent("agent.stop");
}

#[test]
fn a_project_that_is_not_isolated_keeps_its_command() {
    let m = Machine::new();
    let containers = application("port = 3000").replace("\"container\"", "\"standard\"");
    let containers = containers
        .split_once("[workspace.containers.site]")
        .unwrap()
        .1;
    let definition = format!("{DEFINITION}[workspace.containers.site]{containers}");
    m.write(
        "home/spillway/demo/repo/.spillway/project.toml",
        &definition,
    );
    m.commit(&m.repo("demo"));
    data(&m.approve(&[]));
    data(&m.up("feat"));
    assert_ne!(m.read("received"), "");
    assert!(!m.read("engine/log").contains("create"));
}

const ENV_FILE: &str = "[workspace.env_file]\npath = \".env\"\n[workspace.env_file.variables]\n\
                        STACK = \"{name}\"\nDB_PORT = \"{port:db}\"\nTEST_DB_PORT = \"{port:test}\"\n\
                        DB_URL = \"db://localhost:{port:db}/x?a=1&b\"\nSITE = \"{url}\"\n";

impl Machine {
    /// `demo` with an environment file, and what its `up` command finds in it.
    fn with_env_file(definition: &str, ignored: &str) -> Self {
        let m = Self::new();
        let base = "home/spillway/demo/repo";
        m.write(&format!("{base}/.spillway/project.toml"), definition);
        m.write(&format!("{base}/.gitignore"), ignored);
        let body = format!(
            "cat .env > '{}'\ncase $SPILLWAY_WORKSPACE_SLUG in\n\
             demo-feat) {}\n;; demo-feat-2) {}\n;; demo-feat-test) {}\n;; esac",
            m.text("found"),
            m.start("demo-feat", &WEB),
            m.start("demo-feat-2", &WEB),
            m.start("demo-feat-test", &WEB)
        );
        m.hooks("demo", &body);
        m.commit(&m.repo("demo"));
        if definition.contains("up =") {
            data(&m.approve(&[]));
        }
        m
    }

    fn variables(&self, slug: &str) -> std::collections::BTreeMap<String, String> {
        fs::read_to_string(self.worktree(slug).join(".env"))
            .unwrap()
            .lines()
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }
}

#[test]
fn two_workspaces_of_a_project_share_no_name_and_no_port() {
    let m = Machine::with_env_file(&format!("{DEFINITION}{ENV_FILE}"), ".env\n");
    let ups: Vec<_> = std::thread::scope(|s| {
        let started: Vec<_> = ["feat", "feat-2"].map(|b| s.spawn(|| m.up(b))).into();
        started.into_iter().map(|t| t.join().unwrap()).collect()
    });
    ups.iter().for_each(|o| {
        data(o);
    });
    let (one, two) = (m.variables("demo-feat"), m.variables("demo-feat-2"));
    assert_eq!(one["STACK"], "ws-demo-feat");
    assert_eq!(two["STACK"], "ws-demo-feat-2");
    assert_eq!(one["SITE"], "https://demo-feat.dev.example.com");
    let url = format!("'db://localhost:{}/x?a=1&b'", one["DB_PORT"]);
    assert_eq!(one["DB_URL"], url);
    let ports = [&one, &two].map(|v| [v["DB_PORT"].clone(), v["TEST_DB_PORT"].clone()]);
    let distinct: std::collections::BTreeSet<_> = ports.iter().flatten().collect();
    assert_eq!(distinct.len(), 4, "{ports:?}");
    // There before the command, and not in its environment.
    assert!(m.read("found").contains("STACK=ws-demo-feat"));
    assert!(!m.read("received").contains("DB_PORT"));

    // The next start keeps the ports, and what was added to the file.
    let file = m.worktree("demo-feat").join(".env");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, format!("{text}MINE=1\n")).unwrap();
    data(&m.up("feat"));
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        format!("{text}MINE=1\n")
    );

    // Not in the way of `down`, which gives the ports back.
    data(&m.rpc("workspace.down", json!({"slug": "demo-feat"})));
    data(&m.up("feat"));
    assert_eq!(m.variables("demo-feat")["DB_PORT"], one["DB_PORT"]);
}

impl Machine {
    /// A container started by hand, after `up`, that publishes a port of the environment. It has the
    /// name that the documentation advises.
    fn publish(&self, slug: &str, address: &str, port: &str) -> String {
        let database = Container { name: "db", ..WEB };
        let published = format!(
            r#""PortBindings":{{"5432/tcp":[{{"HostIp":"{address}","HostPort":"{port}"}}]}}"#
        );
        let lines = self
            .start(slug, &database)
            .replace(r#""PortBindings":{}"#, &published)
            .replace(&format!("ws-{slug}-db"), &format!("ws-{slug}_test-db"));
        assert!(lines.contains(&published));
        let done = Command::new("/bin/sh").args(["-c", &lines]).status();
        assert!(done.unwrap().success());
        id_of(&format!("ws-{slug}-db"))
    }
}

#[test]
fn a_container_publishes_a_reserved_port_and_leaves_with_its_workspace() {
    let m = Machine::with_env_file(&format!("{DEFINITION}{ENV_FILE}"), ".env\n");
    data(&m.up("feat"));
    data(&m.up("feat-2"));
    let ids = ["demo-feat", "demo-feat-2"]
        .map(|slug| m.publish(slug, "127.0.0.1", &m.variables(slug)["TEST_DB_PORT"]));
    // The names of the second begin like the first's: each is judged with its own ports.
    data(&m.up("feat"));
    data(&m.up("feat-2"));
    for id in &ids {
        assert!(!m.read("engine/log").contains(&format!("stop {id}")));
    }
    data(&m.rpc("workspace.down", json!({"slug": "demo-feat"})));
    let left = ids.map(|id| m.path(&format!("engine/containers/{id}")).exists());
    assert_eq!(left, [false, true]);
}

/// No slug holds a `_`: what follows it is never read as the end of a longer slug.
#[test]
fn a_test_container_is_not_taken_for_one_of_a_branch_named_test() {
    let m = Machine::with_env_file(&format!("{DEFINITION}{ENV_FILE}"), ".env\n");
    data(&m.up("feat"));
    data(&m.up("feat-test"));
    let port = m.variables("demo-feat")["TEST_DB_PORT"].clone();
    let id = m.publish("demo-feat", "127.0.0.1", &port);
    let container = m.path(&format!("engine/containers/{id}"));
    data(&m.up("feat"));
    data(&m.up("feat-test"));
    data(&m.rpc("workspace.down", json!({"slug": "demo-feat-test"})));
    assert!(container.is_file());
    data(&m.rpc("workspace.down", json!({"slug": "demo-feat"})));
    assert!(!container.exists());
}

#[test]
fn a_container_that_publishes_anything_else_is_refused() {
    let m = Machine::with_env_file(&format!("{DEFINITION}{ENV_FILE}"), ".env\n");
    data(&m.up("feat"));
    data(&m.up("feat-2"));
    let own = m.variables("demo-feat")["TEST_DB_PORT"].clone();
    let other = m.variables("demo-feat-2")["TEST_DB_PORT"].clone();
    for (address, port) in [
        ("0.0.0.0", own.as_str()),
        ("", &own),
        ("127.0.0.1", &other),
        ("127.0.0.1", "8080"),
        ("127.0.0.1", ""),
    ] {
        let id = m.publish("demo-feat", address, port);
        let e = failure(&m.up("feat"), "posture_violation");
        let message = e["message"].as_str().unwrap();
        assert!(
            message.contains("published ports: 5432/tcp"),
            "{address}:{port} {e}"
        );
        assert!(m.read("engine/log").contains(&format!("stop {id}")));
    }
}

#[test]
fn a_project_without_an_environment_file_publishes_no_port() {
    let m = Machine::with_env_file(DEFINITION, "");
    m.publish("demo-feat", "127.0.0.1", "20000");
    failure(&m.up("feat"), "posture_violation");
}

#[test]
fn a_workspace_without_an_application_has_its_environment_file_too() {
    let head = DEFINITION.split("[workspace]").next().unwrap();
    let m = Machine::with_env_file(&format!("{head}{ENV_FILE}"), ".env\n");
    data(&m.up("feat"));
    let found = m.variables("demo-feat");
    assert_eq!(found["STACK"], "ws-demo-feat");
    assert_eq!(found["SITE"], "");
}

#[test]
fn an_environment_file_that_is_not_the_projects_to_give_is_refused() {
    let declared = |path: &str| {
        format!(
            "{DEFINITION}{}",
            ENV_FILE.replace("\".env\"", &format!("{path:?}"))
        )
    };
    for (definition, ignored, why) in [
        (declared(".env"), "", "Git must ignore"),
        // Tracked.
        (declared("README"), "README\n", "Git must ignore"),
        (declared(".spillway/x"), "x\n", "not the project's"),
        (
            declared(".env").replace("[workspace]\n", "[workspace]\nreads = [\".env\"]\n"),
            ".env\n",
            "approval",
        ),
    ] {
        let m = Machine::with_env_file(&definition, ignored);
        let e = failure(&m.up("feat"), "not_configured");
        assert!(e["message"].as_str().unwrap().contains(why), "{e}");
        // The command did not run.
        assert!(!m.path("received").exists());
    }
}
