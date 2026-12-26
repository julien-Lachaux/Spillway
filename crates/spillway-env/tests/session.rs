//! The session folder check of `workspace up` and `down` through the built binary, on a throwaway
//! machine. The projects declare no command: a workspace is a worktree only.
#![cfg(all(unix, debug_assertions))]

#[path = "../../spillway-common/tests/support/executable.rs"]
mod executable;

use executable::write_executable;
use std::fs;
use std::io::Write;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::{json, Value};
use tempfile::TempDir;

const SLUG: &str = "demo-feat";

struct Machine {
    dir: TempDir,
}

impl Machine {
    /// Two projects, `demo` and `demo-2`, and the workspaces of `feat` and `other` of `demo`.
    fn new() -> Self {
        let m = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        m.write(
            "root/etc/spillway/environment.conf",
            "SPILLWAY_ENV_NAME=dev-server-1\nSPILLWAY_DEV_DOMAIN=dev.example.com\n",
        );
        m.write("root/etc/spillway/layout-version", "5\n");
        m.program("git", "exec /usr/bin/git \"$@\"");
        m.program("claude-trust", "exit 0");
        // An engine that holds nothing.
        m.program("engine", "echo '[]'");
        for project in ["demo", "demo-2"] {
            let repo = m.repo(project);
            fs::create_dir_all(repo.join("src")).unwrap();
            m.write(
                &format!("home/spillway/{project}/repo/.spillway/project.toml"),
                &format!(
                    "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"{project}\"\n"
                ),
            );
            m.write(&format!("home/spillway/{project}/repo/src/x"), "x\n");
            for args in [
                &["init", "--quiet", "--initial-branch=main"][..],
                &["add", "--all"],
                &["commit", "--quiet", "-m", "c"],
            ] {
                let done = Command::new("/usr/bin/git")
                    .args(args)
                    .current_dir(&repo)
                    .env_clear()
                    .env("HOME", m.path("home"))
                    .env("GIT_AUTHOR_NAME", "t")
                    .env("GIT_AUTHOR_EMAIL", "t@example.com")
                    .env("GIT_COMMITTER_NAME", "t")
                    .env("GIT_COMMITTER_EMAIL", "t@example.com")
                    .status()
                    .unwrap();
                assert!(done.success(), "git {args:?}");
            }
        }
        for branch in ["feat", "other"] {
            ok(&m.rpc("workspace.up", json!({"repo": "demo", "branch": branch})));
        }
        m
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
    }

    fn repo(&self, project: &str) -> PathBuf {
        self.path(&format!("home/spillway/{project}/repo"))
    }

    fn worktree(&self, slug: &str) -> PathBuf {
        self.path(&format!("home/spillway/demo/worktrees/{slug}"))
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.path(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn program(&self, name: &str, body: &str) {
        let file = self.path(&format!("programs/{name}"));
        write_executable(&file, &format!("#!/bin/sh\n{body}\n"));
    }

    fn command(&self, dir: &PathBuf, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_spillway-env"));
        command
            .args(args)
            .current_dir(dir)
            .env_clear()
            .env("HOME", self.path("home"))
            .env("SPILLWAY_TEST_ROOT", self.path("root"))
            .env("SPILLWAY_TEST_PROGRAMS", self.path("programs"))
            .env("SPILLWAY_TEST_UID", "1000")
            .env("SPILLWAY_TEST_WAIT_SECONDS", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn cli(&self, dir: &PathBuf, args: &[&str]) -> Output {
        self.command(dir, args).arg("--json").output().unwrap()
    }

    /// Run from the folder of `demo-2`: an `rpc` call has no session.
    fn rpc(&self, command: &str, args: Value) -> Output {
        let dir = self.repo("demo-2");
        let request =
            json!({"contract": 1, "command": command, "actor": "orchestrator", "args": args});
        let mut child = self
            .command(&dir, &["rpc"])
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
}

#[track_caller]
fn result(o: &Output) -> Value {
    let out = String::from_utf8_lossy(&o.stdout);
    let last = out.lines().last().expect("a result line");
    serde_json::from_str(last).unwrap()
}

#[track_caller]
fn ok(o: &Output) {
    let last = result(o);
    assert_eq!(
        (o.status.code(), &last["ok"]),
        (Some(0), &json!(true)),
        "{last} {}",
        String::from_utf8_lossy(&o.stderr)
    );
}

/// The `details` of a `session_mismatch`.
#[track_caller]
fn refused(o: &Output) -> Value {
    let last = result(o);
    assert_eq!(last["error"]["code"], "session_mismatch", "{last}");
    assert_eq!(o.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(stderr.contains("warning: session_mismatch"), "{stderr}");
    last["error"]["details"].clone()
}

#[test]
fn another_workspace_or_project_cannot_up_or_down_and_nothing_changes() {
    let m = Machine::new();
    symlink(m.worktree("demo-other"), m.path("link")).unwrap();
    let state = m.path("home/.local/state/spillway/workspaces/demo-feat.workspace");
    let before = fs::read(&state).unwrap();
    for dir in [
        m.worktree("demo-other"),
        m.path("link"),
        m.repo("demo-2").join("src"),
    ] {
        refused(&m.cli(&dir, &["workspace", "up", "demo", "feat"]));
        refused(&m.cli(&dir, &["workspace", "down", SLUG, "--force"]));
        // A branch with no workspace yet: no worktree, no state.
        refused(&m.cli(&dir, &["workspace", "up", "demo", "new"]));
    }
    assert_eq!(fs::read(&state).unwrap(), before);
    assert!(m.worktree(SLUG).is_dir());
    assert!(!m.worktree("demo-new").exists());

    let details = refused(&m.cli(&m.repo("demo-2"), &["workspace", "down", SLUG]));
    assert_eq!(details["session"]["project"], "demo-2");
    assert_eq!(details["session"]["branch"], "main");
    assert_eq!(details["target"]["project"], "demo");
    assert_eq!(details["target"]["slug"], SLUG);
    assert_eq!(details["target"]["branch"], "feat");
}

#[test]
fn the_own_worktree_the_main_clone_and_outside_folders_can() {
    let m = Machine::new();
    let worktree = m.worktree(SLUG);
    for dir in [m.repo("demo"), worktree.join("src"), m.path("home")] {
        ok(&m.cli(&dir, &["workspace", "up", "demo", "feat"]));
    }
    ok(&m.cli(&worktree.join("src"), &["workspace", "down", SLUG]));
    assert!(!worktree.exists());
    ok(&m.cli(&m.repo("demo"), &["workspace", "up", "demo", "feat"]));
    ok(&m.cli(&m.path("home"), &["workspace", "down", SLUG]));
}

#[test]
fn rpc_calls_are_not_checked() {
    let m = Machine::new();
    ok(&m.rpc("workspace.up", json!({"repo": "demo", "branch": "feat"})));
    ok(&m.rpc("workspace.down", json!({ "slug": SLUG })));
}

// --- The call journal (`calls.jsonl`) --------------------------------------

const JOURNAL: &str = "home/.local/state/spillway/calls.jsonl";
const ROOT_JOURNAL: &str = "root/var/lib/spillway/calls.jsonl";

impl Machine {
    fn journal(&self, relative: &str) -> Vec<Value> {
        fs::read_to_string(self.path(relative))
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn forget(&self) {
        fs::remove_file(self.path(JOURNAL)).unwrap();
    }
}

#[test]
fn changes_and_refusals_are_journalled_and_reads_are_not() {
    let m = Machine::new();
    // The two `up` of the setup, by the orchestrator.
    let lines = m.journal(JOURNAL);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["command"], "workspace.up");
    assert_eq!(lines[0]["actor"], "orchestrator");
    assert_eq!(lines[0]["target"], SLUG);
    assert_eq!(lines[0]["args"], json!({"repo": "demo", "branch": "feat"}));
    assert_eq!(lines[0]["code"], "ok");
    assert_eq!(lines[0]["v"], 1);
    assert!(lines[0]["duration_ms"].is_u64() && lines[0]["at"].is_string());
    let mode = std::os::unix::fs::PermissionsExt::mode(
        &fs::metadata(m.path(JOURNAL)).unwrap().permissions(),
    );
    assert_eq!(mode & 0o777, 0o600);

    m.forget();
    ok(&m.cli(&m.repo("demo"), &["workspace", "list"]));
    assert!(!m.path(JOURNAL).exists());

    refused(&m.cli(&m.repo("demo-2"), &["workspace", "down", SLUG, "--force"]));
    let lines = m.journal(JOURNAL);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["code"], "session_mismatch");
    assert_eq!(lines[0]["target"], SLUG);
    assert_eq!(lines[0]["actor"], "unknown");
    assert_eq!(lines[0]["args"], json!({"slug": SLUG, "force": true}));
}

#[test]
fn nothing_secret_reaches_the_journal() {
    let m = Machine::new();
    m.forget();
    let token = "ghp_0123456789abcdefABCD";
    let url = format!("https://jane:{token}@github.com/acme/demo");
    m.rpc("repo.prepare", json!({"url": url}));
    m.rpc(
        "identity.setup",
        json!({"emails": {"github": "jane@example.com", "gitlab": "jane@example.com"}}),
    );
    m.rpc("workspace.up", json!({"repo": "demo", "branch": token}));
    let text = fs::read_to_string(m.path(JOURNAL)).unwrap();
    assert_eq!(text.lines().count(), 3, "{text}");
    for secret in [token, "jane", "example.com"] {
        assert!(!text.contains(secret), "{text}");
    }
}

#[test]
fn a_call_as_root_is_journalled_outside_the_agent_home() {
    let m = Machine::new();
    m.forget();
    let dir = m.repo("demo");
    let output = m
        .command(&dir, &["workspace", "down", SLUG, "--json"])
        .env("SPILLWAY_TEST_UID", "0")
        .output()
        .unwrap();
    assert_eq!(result(&output)["error"]["code"], "not_permitted");
    assert!(!m.path(JOURNAL).exists());
    let lines = m.journal(ROOT_JOURNAL);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["code"], "not_permitted");
    assert!(m.worktree(SLUG).is_dir());
}

#[test]
fn a_journal_that_cannot_be_written_only_warns() {
    let m = Machine::new();
    m.forget();
    m.write("home/victim", "kept");
    symlink(m.path("home/victim"), m.path(JOURNAL)).unwrap();
    let output = m.cli(&m.repo("demo"), &["workspace", "down", SLUG]);
    ok(&output);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("not in the call journal"), "{stderr}");
    assert_eq!(fs::read_to_string(m.path("home/victim")).unwrap(), "kept");
}
