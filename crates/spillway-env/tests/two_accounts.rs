//! Approvals with two real accounts: the agents' and the operator's, each with its closed home
//! folder. The other tests tell the program who it is; here the system does. Root only, since
//! it changes account; it creates none and touches nothing outside a temporary folder:
//!
//! `cargo test -p spillway-env --test two_accounts --no-run`, then as root the binary it names,
//! with `--ignored`.
#![cfg(all(target_os = "linux", debug_assertions))]

use std::fs;
use std::os::unix::fs::{chown, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

const AGENT: u32 = 54321;
const OPERATOR: u32 = 54322;
const DEFINITION: &str = "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"demo\"\n\
                          [workspace]\ndown = [\"sh\", \"down.sh\"]\n";

struct Machine {
    dir: tempfile::TempDir,
}

impl Machine {
    fn new() -> Self {
        let m = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        m.folder("", 0, 0o755);
        for folder in ["root/etc/spillway", "root/var/lib/spillway"] {
            m.folder(folder, 0, 0o755);
        }
        // As `setup` makes it.
        m.folder("root/var/lib/spillway/operator", OPERATOR, 0o755);
        m.folder("agent", AGENT, 0o700);
        m.folder("operator", OPERATOR, 0o700);
        m.file(
            "root/etc/passwd",
            0,
            &format!(
                "agent:x:{AGENT}:{AGENT}::/a:/bin/sh\n\
                 spillway-operator:x:{OPERATOR}:{OPERATOR}::/o:/bin/sh\n"
            ),
        );
        m.file(
            "root/etc/spillway/environment.conf",
            0,
            "SPILLWAY_ENV_NAME=e2e\nSPILLWAY_DEV_DOMAIN=dev.example.com\n",
        );
        m.file("root/etc/spillway/layout-version", 0, "6\n");
        for folder in ["", "/demo", "/demo/repo", "/demo/repo/.spillway"] {
            m.folder(&format!("agent/spillway{folder}"), AGENT, 0o755);
        }
        let repo = "agent/spillway/demo/repo";
        m.file(&format!("{repo}/.spillway/project.toml"), AGENT, DEFINITION);
        m.file(&format!("{repo}/down.sh"), AGENT, "echo stopping\n");
        // The program may be in a folder only root can enter. Another process copies it: a copy open
        // here would pass to what the other test starts, and the system runs no file open for writing.
        let copied = Command::new("cp")
            .arg(env!("CARGO_BIN_EXE_spillway-env"))
            .arg(m.path("spillway-env"))
            .status()
            .unwrap();
        assert!(copied.success());
        m
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
    }

    fn folder(&self, relative: &str, owner: u32, mode: u32) {
        let path = self.path(relative);
        fs::create_dir_all(&path).unwrap();
        self.give(&path, owner, mode);
    }

    fn file(&self, relative: &str, owner: u32, text: &str) {
        let path = self.path(relative);
        fs::write(&path, text).unwrap();
        self.give(&path, owner, 0o644);
    }

    fn give(&self, path: &Path, owner: u32, mode: u32) {
        chown(path, Some(owner), Some(owner)).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    fn run(&self, uid: u32, program: &Path, args: &[&str]) -> Output {
        let home = if uid == AGENT { "agent" } else { "operator" };
        Command::new(program)
            .args(args)
            .uid(uid)
            .gid(uid)
            .current_dir(self.path(home))
            .env_clear()
            .env("HOME", self.path(home))
            .env("SPILLWAY_TEST_ROOT", self.path("root"))
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    fn answer(&self, uid: u32, args: &[&str]) -> (Value, String) {
        let o = self.run(
            uid,
            &self.path("spillway-env"),
            &[args, &["--json"]].concat(),
        );
        let text = String::from_utf8(o.stdout).unwrap();
        let last = text.lines().last().expect("a result line");
        (serde_json::from_str(last).unwrap(), text)
    }

    fn pending(&self) -> usize {
        let (answer, _) = self.answer(AGENT, &["project", "review", "--pending"]);
        answer["data"]["commands"].as_array().unwrap().len()
    }
}

#[test]
#[ignore = "needs root, to become each account"]
fn only_the_operator_account_approves_and_the_agents_read_it() {
    let m = Machine::new();
    assert_eq!(m.pending(), 1);
    let (_, copy) = m.answer(AGENT, &["project", "review", "demo", "--contents"]);
    m.file("copy.json", AGENT, &copy);
    let copy = m.path("copy.json");
    let from = ["project", "approve", "--from", copy.to_str().unwrap()];
    let (shown, _) = m.answer(OPERATOR, &from);
    let file = &shown["data"]["commands"][0]["files"][0];
    assert_eq!(file["content"], "echo stopping\n", "{shown}");
    let fingerprint = shown["data"]["fingerprint"].as_str().unwrap();
    let approve = [&from[..], &["--fingerprint", fingerprint]].concat();

    let as_agent = [&approve[..], &["--actor", "operator"]].concat();
    let (refused, _) = m.answer(AGENT, &as_agent);
    assert_eq!(refused["error"]["code"], "not_permitted", "{refused}");
    let folder = m.path("root/var/lib/spillway/operator");
    let forge = format!("echo '{{}}' > '{}/approvals.json'", folder.display());
    let forged = m.run(AGENT, Path::new("/bin/sh"), &["-c", &forge]);
    assert!(!forged.status.success());
    assert_eq!(m.pending(), 1);

    let (done, _) = m.answer(OPERATOR, &approve);
    assert_eq!(done["data"]["approved"], true, "{done}");
    assert_eq!(m.pending(), 0);
    // Neither replaced nor kept busy by the agents' account.
    let harm = format!(
        "cd '{}' || exit 1; rm -f approvals.json; mv approvals.json x; exec 9<lock",
        folder.display()
    );
    assert!(!m
        .run(AGENT, Path::new("/bin/sh"), &["-c", &harm])
        .status
        .success());
    assert_eq!(m.pending(), 0);

    m.file("agent/spillway/demo/repo/down.sh", AGENT, "echo changed\n");
    assert_eq!(m.pending(), 1);
}

#[test]
#[ignore = "needs root, to become each account"]
fn only_the_operator_account_trusts_a_repository_and_the_agents_read_it() {
    let m = Machine::new();
    let listed = || m.answer(AGENT, &["trust", "list"]).0["data"]["repositories"].clone();
    let add = ["trust", "add", "github.com/acme/demo"];
    let as_agent = [&add[..], &["--actor", "operator"]].concat();
    let (refused, _) = m.answer(AGENT, &as_agent);
    assert_eq!(refused["error"]["code"], "not_permitted", "{refused}");
    let folder = m.path("root/var/lib/spillway/operator");
    let write = |script: &str| {
        let script = format!("cd '{}' || exit 1; {script}", folder.display());
        m.run(AGENT, Path::new("/bin/sh"), &["-c", &script])
    };
    assert!(!write("echo '{}' > trusted-repos.json").status.success());
    assert_eq!(listed(), serde_json::json!([]));

    // What root meant to trust is not lost: nothing is written until the setting is right.
    let conf = "root/etc/spillway/environment.conf";
    let settings = fs::read_to_string(m.path(conf)).unwrap();
    let with = |list: &str| {
        let text = format!("{settings}\nSPILLWAY_TRUSTED_REPOS={list}\n");
        fs::write(m.path(conf), text).unwrap();
    };
    with("github.com/acme/site,acme/lib");
    let (refused, _) = m.answer(OPERATOR, &add);
    assert_eq!(refused["error"]["code"], "not_configured", "{refused}");
    let why = refused["error"]["message"].as_str().unwrap();
    assert!(why.contains("SPILLWAY_TRUSTED_REPOS"), "{why}");
    assert!(!folder.join("trusted-repos.json").exists());

    with("github.com/acme/site");
    let (done, _) = m.answer(OPERATOR, &add);
    assert_eq!(done["ok"], true, "{done}");
    let both = serde_json::json!(["github.com/acme/site", "github.com/acme/demo"]);
    assert_eq!(listed(), both);
    // The setting is no longer read: right or wrong, it stops nothing.
    with("acme/lib");
    let (done, _) = m.answer(OPERATOR, &["trust", "remove", "github.com/acme/site"]);
    assert_eq!(done["ok"], true, "{done}");
    assert_eq!(listed(), serde_json::json!(["github.com/acme/demo"]));
    assert!(!write("rm -f trusted-repos.json").status.success());
    assert!(!write("mv trusted-repos.json x").status.success());
    assert_eq!(listed(), serde_json::json!(["github.com/acme/demo"]));
}
