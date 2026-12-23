//! A throwaway project for the end-to-end tests: Git repository, home folder, fake programs.
#![allow(dead_code)] // Each test binary uses its own part.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use sha2::{Digest, Sha256};

pub const BIN: &str = env!("CARGO_BIN_EXE_spillway-project");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
// The managed set of this version: `check` wants the lock to list exactly it.
pub const AGENT: &str = ".claude/agents/spillway-dev-back.md";
pub const LEAD: &str = ".claude/agents/spillway-project-lead.md";
pub const LEAD_TEXT: &str = include_str!("../../managed/agents/project-lead.md");
pub const INSTRUCTIONS: &str = ".spillway/agent-instructions.md";
pub const INSTRUCTIONS_TEXT: &str = include_str!("../../managed/agent-instructions.md");
pub const SCHEMA: &str = ".spillway/schema/project-definition.schema.json";
pub const SCHEMA_TEXT: &str = include_str!("../../../../specs/project-definition.schema.json");
pub const HOOK: &str = ".spillway/hooks/pre-push";
pub const HOOK_TEXT: &str = include_str!("../../hooks/pre-push");
pub const AGENT_TEXT: &str = include_str!("../../managed/agents/dev-back.md");
/// A valid definition.
pub const DEFINITION_TEXT: &str =
    "schema_version = 1\nlanguages = [\"C\"]\n\n[project]\nname = \"demo-lib\"\n";

pub fn sha256(content: &[u8]) -> String {
    Sha256::digest(content)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn stdout(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).expect("stdout is UTF-8")
}

pub fn stderr(o: &Output) -> String {
    String::from_utf8(o.stderr.clone()).expect("stderr is UTF-8")
}

pub fn json(o: &Output) -> serde_json::Value {
    let text = stdout(o);
    assert_eq!(text.lines().count(), 1, "one JSON line: {text}");
    serde_json::from_str(&text).expect("stdout is JSON")
}

pub struct Project {
    pub dir: tempfile::TempDir,
}

impl Project {
    /// A committed project that passes `check`: lock, one agent, the hook, a definition.
    pub fn new() -> Self {
        let p = Self::bare();
        for (path, content, kind) in managed_set() {
            if kind == "hook" {
                p.write_executable(&p.root().join(&path), &content);
            } else {
                p.write(&path, &content);
            }
        }
        p.write(".spillway/project.toml", DEFINITION_TEXT);
        p.write(".spillway/lock.toml", &lock(VERSION, &[]));
        p.commit("start");
        p
    }

    /// An empty Git repository.
    pub fn bare() -> Self {
        let p = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        for d in ["project", "home", "bin", "cache"] {
            fs::create_dir(p.dir.path().join(d)).unwrap();
        }
        p.git(&["init", "-q", "-b", "main"]);
        p
    }

    pub fn root(&self) -> PathBuf {
        self.dir.path().join("project")
    }

    pub fn bin(&self) -> PathBuf {
        self.dir.path().join("bin")
    }

    pub fn write(&self, path: &str, text: &str) {
        let file = self.root().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    /// Write a program from another process: a program still open for writing in this one, or in
    /// a child another test thread is starting, could not be run ("text file busy").
    pub fn write_executable(&self, file: &Path, text: &str) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let mut child = Command::new("sh")
            .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
            .arg(file)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(text.as_bytes()).unwrap();
        drop(stdin);
        assert!(child.wait().unwrap().success());
    }

    /// A command with a clean environment: only this project's home, cache and fake programs.
    pub fn command(&self, program: &str) -> Command {
        // Drop every inherited directory that holds a real queue client, so a machine with
        // runq-remote installed runs the same tests as one without it.
        let inherited = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".into());
        let path = inherited
            .split(':')
            .filter(|d| !d.is_empty() && !std::path::Path::new(d).join("runq-remote").exists())
            .collect::<Vec<_>>()
            .join(":");
        let mut c = Command::new(program);
        c.current_dir(self.root())
            .env_clear()
            .env("PATH", format!("{}:{path}", self.bin().display()))
            .env("HOME", self.dir.path().join("home"))
            // The release key of the machine running the tests is not read.
            .env("SPILLWAY_TEST_ROOT", self.dir.path().join("root"))
            .env("XDG_CACHE_HOME", self.dir.path().join("cache"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
            .stdin(Stdio::null());
        c
    }

    pub fn git(&self, args: &[&str]) -> String {
        let o = self.command("git").args(args).output().unwrap();
        assert!(o.status.success(), "git {args:?}: {}", stderr(&o));
        stdout(&o).trim().to_string()
    }

    pub fn commit(&self, message: &str) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
        self.git(&["rev-parse", "HEAD"])
    }

    pub fn run(&self, args: &[&str]) -> Output {
        self.command(BIN).args(args).output().unwrap()
    }
}

/// The managed set of this version: `(path, content, kind)`, sorted by path.
pub fn managed_set() -> Vec<(String, String, &'static str)> {
    let agents = Path::new(env!("CARGO_MANIFEST_DIR")).join("managed/agents");
    let mut set: Vec<_> = fs::read_dir(agents)
        .unwrap()
        .map(|entry| {
            let file = entry.unwrap().path();
            let name = file.file_name().unwrap().to_str().unwrap();
            let path = format!(".claude/agents/spillway-{name}");
            let content = fs::read_to_string(&file).unwrap();
            (path, content, "agent-definition")
        })
        .collect();
    for (path, content, kind) in [
        (INSTRUCTIONS, INSTRUCTIONS_TEXT, "agent-instructions"),
        (HOOK, HOOK_TEXT, "hook"),
        (SCHEMA, SCHEMA_TEXT, "schema"),
    ] {
        set.push((path.into(), content.into(), kind));
    }
    set.sort();
    set
}

/// A lock for `version` listing the managed set, with binary checksums `(target, sha256)`.
pub fn lock(version: &str, checksums: &[(&str, &str)]) -> String {
    let mut text = format!("lock_format = 1\nversion = \"{version}\"\n\n[checksums]\n");
    for (target, sum) in checksums {
        text.push_str(&format!("{target} = \"{sum}\"\n"));
    }
    for (path, content, kind) in managed_set() {
        let sum = sha256(content.as_bytes());
        text.push_str(&format!(
            "\n[[managed_files]]\npath = \"{path}\"\nsha256 = \"{sum}\"\nkind = \"{kind}\"\n"
        ));
    }
    text
}
