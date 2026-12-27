//! `repo.*` and `identity.*` against the built binary on a throwaway machine. Git is the real
//! one behind a wrapper; the forge is a folder of bare repositories that the account's Git
//! configuration puts in place of the SSH aliases; `ssh-keygen` is a fake. No network, no real
//! key, repository or setting is touched. The cases are those of `repo-add.bats` and
//! `git-identity.bats`.
#![cfg(all(unix, debug_assertions))]

#[path = "../../spillway-common/tests/support/executable.rs"]
mod executable;

use executable::write_executable;
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::{json, Value};
use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_spillway-env");
const SETTINGS_FILE: &str = "root/etc/spillway/environment.conf";
const LAYOUT_FILE: &str = "root/etc/spillway/layout-version";
const SETTINGS: &str = "SPILLWAY_ENV_NAME=dev-server-1\nSPILLWAY_DEV_DOMAIN=dev.example.com\n\
                        SPILLWAY_OPERATOR=Jane Doe\n";
const PRIVATE: &str = "PRIVATE-KEY-MATERIAL";
const URL: &str = "https://github.com/acme/demo";
const GITHUB_EMAIL: &str = "1+jane@users.noreply.github.com";
const GITLAB_EMAIL: &str = "2-jane@users.noreply.gitlab.com";

/// Writes a key pair that differs at each call, and prints a fingerprint from the public key.
const KEYGEN: &str = r#"
case "$1" in
-l) printf '256 SHA256:%s x (ED25519)\n' "$(cksum < "$3" | cut -d' ' -f1)" ;;
*)
  while [ $# -gt 1 ]; do
    case "$1" in -C) comment=$2 ;; -f) file=$2 ;; esac
    shift
  done
  n=$(date +%s%N)
  echo PRIVATE-KEY-MATERIAL > "$file"
  echo "ssh-ed25519 AAAAfake$n $comment" > "$file.pub" ;;
esac
"#;

struct Machine {
    dir: TempDir,
}

impl Machine {
    fn new() -> Self {
        let m = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        for folder in ["root", "home", "programs", "forge"] {
            fs::create_dir(m.path(folder)).unwrap();
        }
        m.write(SETTINGS_FILE, SETTINGS);
        m.write(LAYOUT_FILE, "6\n");
        m.write("root/proc/sys/kernel/hostname", "dev-server-1\n");
        m.program("ssh-keygen", KEYGEN);
        let marks = m.dir.path().display().to_string();
        m.program(
            "git",
            &format!(
                "case \"$*\" in\n\
                 *ls-remote*) if [ -e '{marks}/refused' ]; then\n\
                   echo 'git@forge: Permission denied (publickey).' >&2; exit 128; fi ;;\n\
                 *' push '*) [ ! -e '{marks}/readonly' ] || exit 1 ;;\n\
                 esac\n\
                 exec /usr/bin/git \"$@\""
            ),
        );
        m
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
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

    fn environment(&self, mut command: Command) -> Command {
        command
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.path("home"))
            .env("SPILLWAY_TEST_ROOT", self.path("root"))
            .env("SPILLWAY_TEST_PROGRAMS", self.path("programs"))
            .env("SPILLWAY_TEST_UID", "1000")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        let mut command = self.environment(Command::new(BIN));
        command.args(args).output().unwrap()
    }

    fn call(&self, command: &str, args: Value) -> Output {
        let mut binary = self.environment(Command::new(BIN));
        let mut child = binary.arg("rpc").stdin(Stdio::piped()).spawn().unwrap();
        let request = json!({"contract": 1, "command": command, "args": args}).to_string();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(request.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    /// Git as the account, without the wrapper.
    fn git(&self, folder: &str, args: &[&str]) -> Output {
        let mut git = self.environment(Command::new("/usr/bin/git"));
        git.arg("-C").arg(self.path(folder)).args(args);
        git.output().unwrap()
    }

    #[track_caller]
    fn git_ok(&self, folder: &str, args: &[&str]) -> String {
        let o = self.git(folder, args);
        assert!(o.status.success(), "git {args:?}: {}", text(&o.stderr));
        text(&o.stdout)
    }

    fn commit(&self, folder: &str, file: &str) {
        self.write(&format!("{folder}/{file}"), "x");
        self.git_ok(folder, &["add", "-A"]);
        let identity = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
        let mut args = identity.to_vec();
        args.extend(["commit", "-qm", file]);
        self.git_ok(folder, &args);
    }

    /// A repository on the forge, reachable through `aliases`, with one commit.
    fn forge(&self, path: &str, aliases: &[&str]) {
        let bare = format!("forge/{path}.git");
        fs::create_dir_all(self.path(&bare)).unwrap();
        self.git_ok(&bare, &["init", "-q", "--bare", "-b", "main"]);
        let seed = format!("seed/{path}");
        fs::create_dir_all(self.path(&seed)).unwrap();
        self.git_ok(&seed, &["init", "-q", "-b", "main"]);
        self.write(
            &format!("{seed}/.spillway/project.toml"),
            "[workspace]\nup = [\"./up\"]\n",
        );
        self.write(
            &format!("{seed}/.spillway/lock.toml"),
            "version = \"0.4.0\"\n",
        );
        self.commit(&seed, "README");
        let bare = self.path(&bare).display().to_string();
        self.git_ok(&seed, &["push", "-q", &bare, "main"]);
        self.rewrite(aliases);
    }

    fn rewrite(&self, aliases: &[&str]) {
        let base = format!("url.file://{}/.insteadOf", self.path("forge").display());
        for alias in aliases {
            let value = format!("git@{alias}:");
            self.git_ok("home", &["config", "--global", "--add", &base, &value]);
        }
    }

    /// `demo` of `acme`, cloned.
    fn with_demo() -> Self {
        let m = Self::new();
        m.forge("acme/demo", &["github-acme-demo"]);
        data(&m.call("repo.prepare", json!({"url": URL})));
        data(&m.call("repo.clone", json!({"url": URL})));
        m
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[track_caller]
fn reply(o: &Output) -> Value {
    let out = text(&o.stdout);
    assert_eq!(
        out.lines().count(),
        1,
        "one line: {out:?} {}",
        text(&o.stderr)
    );
    for stream in [&out, &text(&o.stderr)] {
        assert!(!stream.contains(PRIVATE), "a private key was printed");
        assert!(!stream.contains("users.noreply"), "an address was printed");
    }
    serde_json::from_str(&out).unwrap()
}

#[track_caller]
fn data(o: &Output) -> Value {
    let reply = reply(o);
    assert_eq!(o.status.code(), Some(0), "{reply} {}", text(&o.stderr));
    reply["data"].clone()
}

#[track_caller]
fn failure(o: &Output, code: &str, status: i32) -> Value {
    let reply = reply(o);
    assert_eq!(o.status.code(), Some(status), "{reply}");
    assert_eq!(reply["error"]["code"], code, "{reply}");
    reply["error"].clone()
}

fn message(error: &Value) -> &str {
    error["message"].as_str().unwrap()
}

fn projects(m: &Machine) -> Vec<String> {
    data(&m.call("repo.list", json!({})))["repositories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["project"].as_str().unwrap().to_string())
        .collect()
}

// --- repo.prepare -----------------------------------------------------------

#[test]
fn prepare_makes_one_private_key_and_alias_and_is_idempotent() {
    let m = Machine::new();
    m.write("home/.ssh/config", "Host other\n");
    let first = data(&m.call("repo.prepare", json!({"url": URL})));
    assert_eq!(first["project"], "demo");
    assert_eq!(first["key_title"], "spillway-agent@dev-server-1");
    assert_eq!(first["read"], false);
    assert!(first.get("old_fingerprint").is_none());
    let public = first["public_key"].as_str().unwrap();
    assert!(public.starts_with("ssh-ed25519 ") && public.ends_with(" github.com/acme/demo"));
    assert!(first["fingerprint"]
        .as_str()
        .unwrap()
        .starts_with("SHA256:"));

    assert_eq!(data(&m.call("repo.prepare", json!({"url": URL}))), first);

    let config = fs::read_to_string(m.path("home/.ssh/config")).unwrap();
    let include = format!(
        "Include {}/*.conf\n",
        m.path("home/.ssh/config.d").display()
    );
    assert_eq!(config, format!("{include}Host other\n"));
    let alias = fs::read_to_string(m.path("home/.ssh/config.d/github-acme-demo.conf")).unwrap();
    for line in [
        "Host github-acme-demo",
        "HostName github.com",
        "IdentitiesOnly yes",
        "StrictHostKeyChecking yes",
    ] {
        assert!(alias.contains(line), "{line}: {alias}");
    }
    let hosts = fs::read_to_string(m.path("home/.ssh/known_hosts.forges")).unwrap();
    assert!(hosts.contains("github.com ssh-ed25519 ") && hosts.contains("gitlab.com "));
    for file in [
        "config",
        "known_hosts.forges",
        "config.d/github-acme-demo.conf",
    ] {
        let path = m.path(&format!("home/.ssh/{file}"));
        let mode = fs::metadata(path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "{file}");
    }

    // For people: the key and the page where it goes.
    let o = m.run(&["repo", "prepare", URL]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let out = text(&o.stdout);
    assert!(out.contains(public));
    assert!(out.contains("https://github.com/acme/demo/settings/keys/new"));
    assert!(!out.contains(PRIVATE));
}

#[test]
fn rotate_replaces_the_key_and_gives_the_old_fingerprint() {
    let m = Machine::new();
    let first = data(&m.call("repo.prepare", json!({"url": URL})));
    let second = data(&m.call("repo.prepare", json!({"url": URL, "rotate": true})));
    assert_eq!(second["old_fingerprint"], first["fingerprint"]);
    assert_ne!(second["public_key"], first["public_key"]);
    let o = m.run(&["repo", "prepare", URL, "--rotate", "--json"]);
    assert_eq!(data(&o)["old_fingerprint"], second["fingerprint"]);
}

#[test]
fn unsupported_urls_and_shared_aliases_are_refused_before_anything() {
    let m = Machine::new();
    for url in [
        "https://bitbucket.org/a/b",
        "https://github.com/onlyrepo",
        "https://github.com/a/b/c",
        "https://github.com/a/../../etc",
        "https://github.com/a/b;rm -rf ~",
    ] {
        for command in ["repo.prepare", "repo.clone"] {
            failure(&m.call(command, json!({"url": url})), "unsupported_url", 1);
        }
    }
    assert!(!m.path("home/.ssh").exists());
    failure(&m.call("repo.prepare", json!({})), "invalid_request", 2);
    failure(
        &m.call("repo.prepare", json!({"url": URL, "key": "x"})),
        "invalid_request",
        2,
    );

    data(&m.call("repo.prepare", json!({"url": "git@github.com:a/b-c"})));
    let other = m.call("repo.prepare", json!({"url": "git@github.com:a-b/c"}));
    assert!(message(&failure(&other, "unsupported_url", 1)).contains("a/b-c"));
}

// --- repo.clone, repo.list, repo.check --------------------------------------

#[test]
fn clone_needs_an_accepted_key() {
    let m = Machine::new();
    m.forge("acme/demo", &["github-acme-demo"]);
    let none = m.call("repo.clone", json!({"url": URL}));
    failure(&none, "deploy_key_rejected", 1);
    data(&m.call("repo.prepare", json!({"url": URL})));
    m.write("refused", "");
    failure(
        &m.call("repo.clone", json!({"url": URL})),
        "deploy_key_rejected",
        1,
    );
    assert!(!m.path("home/spillway/demo").exists());

    // An alias with nothing behind it: the forge does not answer.
    fs::remove_file(m.path("refused")).unwrap();
    let away = "git@github.com:acme/away";
    data(&m.call("repo.prepare", json!({"url": away})));
    m.rewrite(&["github-acme-away"]);
    failure(
        &m.call("repo.clone", json!({"url": away})),
        "clone_failed",
        1,
    );
}

#[test]
fn clone_then_list_and_check() {
    let m = Machine::new();
    m.forge("acme/demo", &["github-acme-demo"]);
    assert_eq!(projects(&m), Vec::<String>::new());
    data(&m.call("repo.prepare", json!({"url": URL})));
    let cloned = data(&m.call("repo.clone", json!({"url": URL})));
    let dir = m.path("home/spillway/demo/repo");
    assert_eq!(cloned["project"], "demo");
    assert_eq!(cloned["forge"], "github.com");
    assert_eq!(cloned["dir"], dir.display().to_string());
    assert_eq!(cloned["remote"], "github/acme/demo");
    assert_eq!(cloned["default_branch"], "main");
    assert_eq!(cloned["has_up_command"], true);
    assert_eq!(cloned["min_version"], "0.4.0");
    assert!(cloned["last_fetch"].as_str().unwrap().ends_with('Z'));
    assert_eq!(cloned["key"]["read"], true);
    assert_eq!(cloned["key"]["write"], true);
    for folder in ["worktrees", "briefs"] {
        assert!(
            m.path("home/spillway/demo").join(folder).is_dir(),
            "{folder}"
        );
    }
    // The dry run leaves nothing on the forge.
    let refs = m.git_ok("forge/acme/demo.git", &["for-each-ref"]);
    assert!(!refs.contains("spillway-write-check"), "{refs}");

    // A second clone fetches the existing one.
    m.commit("seed/acme/demo", "more");
    let bare = m.path("forge/acme/demo.git").display().to_string();
    m.git_ok("seed/acme/demo", &["push", "-q", &bare, "main"]);
    data(&m.call("repo.clone", json!({"url": "git@github.com:Acme/demo.git"})));
    let log = m.git_ok("home/spillway/demo/repo", &["log", "--all", "--format=%s"]);
    assert!(log.contains("more"));
    assert_eq!(projects(&m), ["demo"]);

    let listed = &data(&m.call("repo.list", json!({})))["repositories"][0];
    assert_eq!(
        listed["key"],
        json!({"fingerprint": cloned["key"]["fingerprint"]})
    );
    // Which of its agents must be isolated follows the settings.
    assert_eq!(listed["isolation_required"], "always");
    for (more, required) in [
        ("SPILLWAY_TRUSTED_REPOS=github.com/acme/demo", "top_level"),
        (
            "SPILLWAY_ROLES=dev\nSPILLWAY_TRUSTED_REPOS=github.com/acme/demo",
            "never",
        ),
    ] {
        m.write(SETTINGS_FILE, &format!("{SETTINGS}{more}\n"));
        let listed = data(&m.call("repo.list", json!({})));
        assert_eq!(listed["repositories"][0]["isolation_required"], required);
    }
    m.write(SETTINGS_FILE, SETTINGS);

    m.write("readonly", "");
    let checked = data(&m.call("repo.check", json!({"project": "demo"})));
    assert_eq!(
        (&checked["key"]["read"], &checked["key"]["write"]),
        (&json!(true), &json!(false))
    );
    m.write("refused", "");
    let checked = data(&m.call("repo.check", json!({"project": "demo"})));
    assert_eq!(
        (&checked["key"]["read"], &checked["key"]["write"]),
        (&json!(false), &Value::Null)
    );
    for command in ["repo.check", "repo.remove"] {
        failure(
            &m.call(command, json!({"project": "none"})),
            "unknown_repo",
            1,
        );
    }

    let o = m.run(&["repo", "list"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(text(&o.stdout).contains("github/acme/demo"));
}

#[test]
fn write_access_on_an_empty_repository_is_not_tested() {
    let m = Machine::new();
    fs::create_dir_all(m.path("forge/acme/demo.git")).unwrap();
    m.git_ok("forge/acme/demo.git", &["init", "-q", "--bare"]);
    m.rewrite(&["github-acme-demo"]);
    data(&m.call("repo.prepare", json!({"url": URL})));
    let cloned = data(&m.call("repo.clone", json!({"url": URL})));
    assert_eq!(cloned["key"]["write"], Value::Null);
}

#[test]
fn one_name_one_place_and_groups_separate_them() {
    let m = Machine::with_demo();
    m.forge("other/demo", &["github-other-demo"]);
    let other = json!({"url": "git@github.com:other/demo.git"});
    data(&m.call("repo.prepare", other.clone()));
    let refused = failure(&m.call("repo.clone", other.clone()), "clone_failed", 1);
    assert!(message(&refused).contains("different repository already lives"));

    // Into a group: the same name is then free at the root.
    let moved = data(&m.call("repo.move", json!({"project": "demo", "group": "grp"})));
    assert_eq!(moved["project"], "grp/demo");
    assert!(m.path("home/spillway/grp/.spillway-group").is_file());
    assert!(!m.path("home/spillway/demo").exists());
    data(&m.call("repo.clone", other));
    assert_eq!(projects(&m), ["demo", "grp/demo"]);

    // Two projects of that name: a bare name does not choose.
    let ambiguous = m.call("repo.check", json!({"project": "demo"}));
    assert_eq!(
        failure(&ambiguous, "invalid_request", 2)["details"]["candidates"],
        json!(["demo", "grp/demo"])
    );
    let taken = m.call("repo.move", json!({"project": "grp/demo", "group": null}));
    assert!(message(&failure(&taken, "invalid_request", 2)).contains("already exists"));
}

#[test]
fn a_group_and_a_project_do_not_share_a_name() {
    let m = Machine::with_demo();
    m.forge("acme/grp", &["github-acme-grp"]);
    let url = json!({"url": "git@github.com:acme/grp"});
    data(&m.call("repo.prepare", url.clone()));
    data(&m.call("repo.clone", url.clone()));
    let refused = m.call("repo.move", json!({"project": "demo", "group": "grp"}));
    assert!(message(&failure(&refused, "invalid_request", 2)).contains("already a project"));

    for group in ["..", "a/b", ""] {
        let o = m.call("repo.move", json!({"project": "demo", "group": group}));
        failure(&o, "invalid_request", 2);
    }
    let o = m.run(&["repo", "move", "grp", "box", "--json"]);
    data(&o);
    data(&m.call("repo.move", json!({"project": "demo", "group": "grp"})));
    // `grp` is now a group: the repository of that name cannot come back to the root.
    let back = m.call("repo.move", json!({"project": "box/grp", "group": null}));
    assert!(message(&failure(&back, "invalid_request", 2)).contains("already a group"));
}

#[test]
fn move_keeps_the_worktrees_and_back_to_the_root() {
    let m = Machine::with_demo();
    let inside = m.path("home/spillway/demo/worktrees/by-hand");
    let outside = m.path("elsewhere");
    for (path, branch) in [(&inside, "one"), (&outside, "two")] {
        let path = path.display().to_string();
        m.git_ok(
            "home/spillway/demo/repo",
            &["worktree", "add", "-q", "-b", branch, &path],
        );
    }
    data(&m.call("repo.move", json!({"project": "demo", "group": "grp"})));
    for folder in ["home/spillway/grp/demo/worktrees/by-hand", "elsewhere"] {
        m.git_ok(folder, &["status"]);
    }
    let o = m.run(&["repo", "move", "grp/demo", "--root", "--json"]);
    assert_eq!(data(&o)["project"], "demo");
    for folder in ["home/spillway/demo/worktrees/by-hand", "elsewhere"] {
        m.git_ok(folder, &["status"]);
    }
}

// --- repo.remove ------------------------------------------------------------

#[test]
fn a_project_with_workspaces_is_neither_removed_nor_moved() {
    let m = Machine::with_demo();
    fs::create_dir_all(m.path("home/spillway/demo/worktrees/demo-fix")).unwrap();
    m.write(
        "home/.local/state/spillway/workspaces/demo-fix.workspace",
        "",
    );
    for (command, args) in [
        ("repo.remove", json!({"project": "demo", "force": true})),
        ("repo.move", json!({"project": "demo", "group": "grp"})),
    ] {
        let error = failure(&m.call(command, args), "repo_in_use", 1);
        assert_eq!(error["details"]["workspaces"], json!(["demo-fix"]));
    }
    assert!(m.path("home/spillway/demo/repo/README").is_file());
}

#[test]
fn remove_keeps_unsaved_work_unless_forced() {
    let m = Machine::with_demo();
    let repo = "home/spillway/demo/repo";
    let remove = json!({"project": "demo"});
    let dirty = |m: &Machine, why: &str| {
        let error = failure(&m.call("repo.remove", remove.clone()), "worktree_dirty", 1);
        assert!(message(&error).contains(why), "{why}: {error}");
    };

    m.write(&format!("{repo}/untracked"), "x");
    dirty(&m, "uncommitted");
    fs::remove_file(m.path(&format!("{repo}/untracked"))).unwrap();

    m.git_ok(repo, &["switch", "-q", "-c", "local"]);
    m.commit(repo, "unpushed");
    m.git_ok(repo, &["switch", "-q", "main"]);
    dirty(&m, "missing from the remote");

    let fingerprint =
        data(&m.call("repo.list", json!({})))["repositories"][0]["key"]["fingerprint"].clone();
    let removed = data(&m.call("repo.remove", json!({"project": "demo", "force": true})));
    assert_eq!(
        removed,
        json!({"project": "demo", "fingerprint": fingerprint})
    );
    assert!(!m.path("home/spillway/demo").exists());
    for file in [
        "repos/github-acme-demo",
        "repos/github-acme-demo.pub",
        "config.d/github-acme-demo.conf",
    ] {
        assert!(!m.path(&format!("home/.ssh/{file}")).exists(), "{file}");
    }
}

#[test]
fn a_key_shared_with_another_clone_stays() {
    let m = Machine::with_demo();
    let second = m.path("home/spillway/grp/demo/repo").display().to_string();
    let remote = "git@github-acme-demo:acme/demo.git";
    m.git_ok("home", &["clone", "-q", remote, &second]);
    m.write("home/spillway/grp/.spillway-group", "");
    data(&m.call("repo.remove", json!({"project": "grp/demo"})));
    assert!(m.path("home/.ssh/repos/github-acme-demo").is_file());
    assert_eq!(projects(&m), ["demo"]);
}

#[test]
fn remove_takes_the_worktrees_and_leaves_the_documents() {
    let m = Machine::with_demo();
    m.write("home/spillway/demo/briefs/notes.md", "kept");
    let outside = m.path("elsewhere").display().to_string();
    m.git_ok(
        "home/spillway/demo/repo",
        &["worktree", "add", "-q", "-b", "other", &outside],
    );
    let o = m.run(&["repo", "remove", "demo", "--json"]);
    data(&o);
    assert!(!m.path("elsewhere").exists());
    assert!(!m.path("home/spillway/demo/repo").exists());
    assert!(m.path("home/spillway/demo/briefs/notes.md").is_file());
}

// --- Settings, layout and locks ---------------------------------------------

#[test]
fn the_root_of_the_projects_is_a_setting() {
    let m = Machine::new();
    m.forge("acme/demo", &["github-acme-demo"]);
    let elsewhere = m.path("srv");
    m.write(
        SETTINGS_FILE,
        &format!("{SETTINGS}SPILLWAY_ROOT={}\n", elsewhere.display()),
    );
    data(&m.call("repo.prepare", json!({"url": URL})));
    data(&m.call("repo.clone", json!({"url": URL})));
    assert!(elsewhere.join("demo/repo/.git").is_dir());

    for bad in ["relative", "/a/../b"] {
        m.write(SETTINGS_FILE, &format!("{SETTINGS}SPILLWAY_ROOT={bad}\n"));
        failure(&m.call("repo.list", json!({})), "not_configured", 1);
    }
}

#[test]
fn another_layout_or_a_migration_blocks_changes_but_not_reads() {
    let m = Machine::with_demo();
    let prepare = json!({"url": URL});
    for (version, advice) in [
        ("3\n", "spillway-migrate apply"),
        ("9\n", "update Spillway"),
        ("abc\n", "unknown"),
    ] {
        m.write(LAYOUT_FILE, version);
        let error = failure(
            &m.call("repo.prepare", prepare.clone()),
            "not_configured",
            1,
        );
        assert!(message(&error).contains(advice), "{error}");
        let o = m.call("repo.list", json!({}));
        data(&o);
        assert!(text(&o.stderr).contains("warning"));
    }
    fs::remove_file(m.path(LAYOUT_FILE)).unwrap();
    failure(
        &m.call("repo.prepare", prepare.clone()),
        "not_configured",
        1,
    );

    m.write(LAYOUT_FILE, "6\n");
    m.write("root/run/spillway/spillway-migrate.lock", "");
    let held = fs::File::open(m.path("root/run/spillway/spillway-migrate.lock")).unwrap();
    held.lock().unwrap();
    let error = failure(&m.call("repo.prepare", prepare.clone()), "busy", 1);
    assert!(message(&error).contains("migration"));
    drop(held);

    let held = fs::File::open(m.path("home/.local/state/spillway/repos.lock")).unwrap();
    held.lock().unwrap();
    failure(&m.call("repo.prepare", prepare), "busy", 1);
    data(&m.call("repo.list", json!({})));
}

#[test]
fn repo_commands_refuse_root() {
    let m = Machine::new();
    let mut command = m.environment(Command::new(BIN));
    command
        .args(["repo", "prepare", URL, "--json"])
        .env("SPILLWAY_TEST_UID", "0");
    failure(&command.output().unwrap(), "not_permitted", 1);
    assert!(!m.path("home/.ssh").exists());
}

// --- identity ---------------------------------------------------------------

const MODEL: &str = "mistral/devstral-2@25.12";

/// What a shell that runs the export line then has.
fn exported(m: &Machine, args: &[&str]) -> [String; 3] {
    let mut full = vec!["identity", "export"];
    full.extend(args);
    let o = m.run(&full);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let script = "eval \"$1\"; printf '%s\\n' \"$GIT_AUTHOR_NAME\" \"$GIT_COMMITTER_NAME\" \
                  \"$SPILLWAY_MODEL\"";
    let shell = Command::new("/bin/sh")
        .args(["-c", script, "sh", &text(&o.stdout)])
        .env_clear()
        .output()
        .unwrap();
    let lines: Vec<_> = text(&shell.stdout).lines().map(String::from).collect();
    lines.try_into().unwrap()
}

#[test]
fn export_and_show_name_operator_agent_and_model() {
    let m = Machine::new();
    let name = format!("Jane Doe via Spillway Agent ({MODEL})");
    assert_eq!(exported(&m, &[MODEL]), [&name, &name, MODEL]);
    let human = "Jane Doe via Spillway Agent (human)";
    assert_eq!(exported(&m, &["--human"]), [human, human, "human"]);
    for model in [
        "anthropic/claude-opus-5-5@20261101",
        "ollama/qwen3-coder:8b@q4_k_m",
    ] {
        assert_eq!(exported(&m, &[model])[2], model);
    }
    let shown = data(&m.call("identity.show", json!({"model": MODEL})));
    assert_eq!(
        shown,
        json!({"name": name, "env": {"GIT_AUTHOR_NAME": name, "GIT_COMMITTER_NAME": name,
                                     "SPILLWAY_MODEL": MODEL}})
    );
    let shown = data(&m.call("identity.show", json!({"human": true})));
    assert_eq!(shown["name"], human);

    m.write(
        SETTINGS_FILE,
        "SPILLWAY_OPERATOR=\"Zoé d'Arc $(id) `id`\"\n",
    );
    assert_eq!(
        exported(&m, &["--human"])[0],
        "Zoé d'Arc $(id) `id` via Spillway Agent (human)"
    );
}

#[test]
fn invalid_models_print_nothing_on_stdout() {
    let m = Machine::new();
    for model in [
        "not-a-model",
        "mistral/devstral-2",
        "devstral-2@25.12",
        "",
        "mistral/x@1<evil>",
        "mistral/x@1\nfoo",
        "mistral/x@1;rm -rf",
    ] {
        let o = m.run(&["identity", "export", model]);
        assert_eq!(o.status.code(), Some(2), "{model:?}");
        assert!(o.stdout.is_empty(), "{model:?}");
        failure(
            &m.call("identity.show", json!({"model": model})),
            "invalid_request",
            2,
        );
    }
    for args in [json!({}), json!({"model": MODEL, "human": true})] {
        failure(&m.call("identity.show", args), "invalid_request", 2);
    }
    // Shell code does not travel over rpc.
    failure(
        &m.call("identity.export", json!({"human": true})),
        "invalid_request",
        2,
    );
}

#[test]
fn the_operator_comes_from_the_settings_file_only() {
    let m = Machine::new();
    let mut command = m.environment(Command::new(BIN));
    command
        .args(["identity", "export", "--human"])
        .env("SPILLWAY_OPERATOR", "Forged");
    assert!(text(&command.output().unwrap().stdout).contains("Jane Doe"));

    m.write(SETTINGS_FILE, "SPILLWAY_ENV_NAME=dev-1\n");
    let o = m.run(&["identity", "export", "--human"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(o.stdout.is_empty() && text(&o.stderr).contains("SPILLWAY_OPERATOR"));
    failure(
        &m.call("identity.show", json!({"human": true})),
        "not_configured",
        1,
    );
}

fn setup(m: &Machine) -> Output {
    m.call(
        "identity.setup",
        json!({"emails": {"github": GITHUB_EMAIL, "gitlab": GITLAB_EMAIL}}),
    )
}

#[test]
fn setup_is_idempotent_and_never_returns_an_address() {
    let m = Machine::new();
    let before = data(&m.call("identity.status", json!({})));
    assert_eq!(
        before,
        json!({"operator_set": true, "use_config_only": false,
               "emails": {"github": false, "gitlab": false}})
    );
    m.git_ok("home", &["config", "--global", "user.name", "Old"]);
    let after = data(&setup(&m));
    assert_eq!(
        after,
        json!({"operator_set": true, "use_config_only": true,
               "emails": {"github": true, "gitlab": true}})
    );
    assert_eq!(data(&setup(&m)), after);
    assert!(!m
        .git("home", &["config", "--global", "user.name"])
        .status
        .success());
    let key = "includeIf.hasconfig:remote.*.url:git@github-*:*/**.path";
    let includes = m.git_ok("home", &["config", "--global", "--get-all", key]);
    assert_eq!(includes.lines().count(), 1);

    for args in [
        &["identity", "status"][..],
        &[
            "identity",
            "setup",
            "--github-email",
            GITHUB_EMAIL,
            "--gitlab-email",
            GITLAB_EMAIL,
        ],
    ] {
        let o = m.run(args);
        assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
        assert!(!text(&o.stdout).contains("users.noreply"));
    }
}

#[test]
fn setup_refuses_addresses_without_repeating_them() {
    let m = Machine::new();
    for emails in [
        json!({"github": GITHUB_EMAIL}),
        json!({"github": GITHUB_EMAIL, "gitlab": "x\n[core]\nsshCommand=id"}),
        json!({"github": GITHUB_EMAIL, "gitlab": GITLAB_EMAIL, "other": "a@b"}),
        json!(GITHUB_EMAIL),
    ] {
        let o = m.call("identity.setup", json!({"emails": emails}));
        failure(&o, "invalid_request", 2);
        assert!(!text(&o.stdout).contains("sshCommand"));
    }
    assert!(!m.path("home/.config/git").exists());
}

/// Commits in a new repository with `remote`, as a shell that ran the export line would.
fn commit_as(m: &Machine, folder: &str, remote: Option<&str>, model: Option<&str>) -> Output {
    fs::create_dir_all(m.path(folder)).unwrap();
    m.git_ok(folder, &["init", "-q"]);
    if let Some(remote) = remote {
        m.git_ok(folder, &["remote", "add", "origin", remote]);
    }
    m.write(&format!("{folder}/f"), "a");
    m.git_ok(folder, &["add", "f"]);
    let mut git = m.environment(Command::new("/usr/bin/git"));
    git.arg("-C")
        .arg(m.path(folder))
        .args(["commit", "-qm", "test"]);
    if let Some(model) = model {
        let name = exported(m, &[model])[0].clone();
        git.env("GIT_AUTHOR_NAME", &name)
            .env("GIT_COMMITTER_NAME", &name);
    }
    git.output().unwrap()
}

#[test]
fn git_commits_only_with_an_identity_and_the_address_of_the_forge() {
    let m = Machine::new();
    data(&setup(&m));
    let github = Some("git@github-jane-site:jane-doe/site.git");
    let gitlab = Some("git@gitlab-group-sub-project:group/sub/project.git");
    assert!(!commit_as(&m, "anonymous", github, None).status.success());
    for (folder, remote, model, email) in [
        ("hub", github, MODEL, GITHUB_EMAIL),
        ("lab", gitlab, "--human", GITLAB_EMAIL),
    ] {
        let o = commit_as(&m, folder, remote, Some(model));
        assert!(o.status.success(), "{}", text(&o.stderr));
        let label = model.trim_start_matches("--");
        assert_eq!(
            m.git_ok(folder, &["log", "-1", "--format=%an <%ae>"])
                .trim(),
            format!("Jane Doe via Spillway Agent ({label}) <{email}>")
        );
    }
    assert!(!commit_as(&m, "nowhere", None, Some("--human"))
        .status
        .success());
}

// --- group.* ----------------------------------------------------------------

const CONTEXT: &str = "https://github.com/acme/context";
const CLONE: &str = "home/spillway/shop/context";

/// `shop`, with `acme/context` as its shared context, cloned.
fn with_context() -> Machine {
    let m = Machine::new();
    m.forge("acme/context", &["github-acme-context"]);
    data(&m.call("group.set", set("Site and API", json!(CONTEXT))));
    data(&m.call("repo.prepare", json!({ "url": CONTEXT })));
    data(&m.call("group.sync", sync_args()));
    m
}

fn sync_args() -> Value {
    json!({"name": "shop", "context": CONTEXT})
}

fn set(description: &str, context: Value) -> Value {
    json!({"name": "shop", "description": description, "context": context})
}

fn groups(m: &Machine) -> Value {
    data(&m.call("group.list", json!({})))["groups"].clone()
}

/// One more commit of `seed/acme/context` on the forge.
fn publish(m: &Machine, file: &str, force: bool) {
    m.commit("seed/acme/context", file);
    let bare = m.path("forge/acme/context.git").display().to_string();
    let push = if force { "+main" } else { "main" };
    m.git_ok("seed/acme/context", &["push", "-q", &bare, push]);
}

#[test]
fn a_group_is_created_changed_and_listed() {
    let m = Machine::with_demo();
    assert_eq!(groups(&m), json!([]));
    let made = data(&m.call("group.set", set("  Site and API ", Value::Null)));
    assert_eq!(made["description"], "Site and API");
    assert_eq!(made["context"], Value::Null);
    assert_eq!(made["removed_key"], Value::Null);
    let at = made["updated_at"].as_str().unwrap();
    assert!(at.ends_with('Z'), "{at}");

    // The same again changes nothing.
    let marker = "home/spillway/shop/.spillway-group";
    let before = fs::read(m.path(marker)).unwrap();
    data(&m.call("group.set", set("Site and API", Value::Null)));
    assert_eq!(fs::read(m.path(marker)).unwrap(), before);
    let mode = fs::metadata(m.path(marker)).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);

    data(&m.call("repo.move", json!({"project": "demo", "group": "shop"})));
    let o = m.run(&[
        "group",
        "set",
        "shop",
        "--description",
        "Shop",
        "--no-context",
        "--json",
    ]);
    data(&o);
    let all = groups(&m);
    assert_eq!(all[0]["name"], "shop");
    assert_eq!(all[0]["description"], "Shop");
    assert_eq!(all[0]["projects"], json!(["shop/demo"]));
    let shown = text(&m.run(&["group", "list"]).stdout);
    assert!(shown.starts_with("shop "), "{shown}");

    // The call journal has the name only.
    let journal = fs::read_to_string(m.path("home/.local/state/spillway/calls.jsonl")).unwrap();
    let line = journal.lines().find(|l| l.contains("group.set")).unwrap();
    let line: Value = serde_json::from_str(line).unwrap();
    assert_eq!(line["args"], json!({"name": "shop"}));
    assert_eq!(line["target"], "shop");
}

#[test]
fn a_group_made_by_a_move_is_listed_and_can_be_described() {
    let m = Machine::with_demo();
    data(&m.call("repo.move", json!({"project": "demo", "group": "My.Group"})));
    let all = groups(&m);
    assert_eq!(all[0]["name"], "My.Group");
    assert_eq!(all[0]["description"], "");
    assert_eq!(all[0]["updated_at"], Value::Null);
    let args = json!({"name": "My.Group", "description": "d", "context": null});
    assert_eq!(data(&m.call("group.set", args))["description"], "d");
}

#[test]
fn wrong_values_of_a_group_are_refused_before_anything() {
    let m = Machine::with_demo();
    for name in ["", "..", "a/b", "Shop", "-shop", "demo"] {
        let args = json!({"name": name, "description": "", "context": null});
        failure(&m.call("group.set", args), "invalid_request", 2);
    }
    for args in [
        set("two\nlines", Value::Null),
        set(&"a".repeat(501), Value::Null),
        set("", json!(3)),
        json!({"name": "shop", "description": ""}),
        json!({"name": "shop", "context": null}),
        json!({"name": "shop", "description": "", "context": null, "force": true}),
    ] {
        failure(&m.call("group.set", args), "invalid_request", 2);
    }
    for url in ["https://evil.example/a/b", "https://u:p@github.com/a/b"] {
        failure(
            &m.call("group.set", set("", json!(url))),
            "unsupported_url",
            1,
        );
    }
    let unknown = m.call("group.sync", sync_args());
    failure(&unknown, "invalid_request", 2);
    assert!(!m.path("home/spillway/shop").exists());

    // Not through a link.
    fs::create_dir(m.path("elsewhere")).unwrap();
    std::os::unix::fs::symlink(m.path("elsewhere"), m.path("home/spillway/shop")).unwrap();
    failure(
        &m.call("group.set", set("", Value::Null)),
        "runtime_error",
        1,
    );
    assert_eq!(fs::read_dir(m.path("elsewhere")).unwrap().count(), 0);
}

#[test]
fn a_context_is_cloned_once_its_key_is_accepted() {
    let m = Machine::new();
    m.forge("acme/context", &["github-acme-context"]);
    let sync = sync_args();
    data(&m.call("group.set", set("", Value::Null)));
    let none = m.call("group.sync", sync.clone());
    assert!(message(&failure(&none, "invalid_request", 2)).contains("no shared context"));

    let saved = data(&m.call("group.set", set("", json!(CONTEXT))));
    assert_eq!(saved["context"]["remote"], "github/acme/context");
    assert_eq!(saved["context"]["cloned"], false);
    assert_eq!(saved["context"]["key"], json!({"fingerprint": null}));
    failure(
        &m.call("group.sync", sync.clone()),
        "deploy_key_rejected",
        1,
    );
    let key = data(&m.call("repo.prepare", json!({ "url": CONTEXT })));
    m.write("refused", "");
    failure(
        &m.call("group.sync", sync.clone()),
        "deploy_key_rejected",
        1,
    );
    assert!(!m.path(CLONE).exists());

    fs::remove_file(m.path("refused")).unwrap();
    let context = data(&m.call("group.sync", sync))["context"].clone();
    assert_eq!(context["cloned"], true);
    assert_eq!(context["dir"], m.path(CLONE).display().to_string());
    assert_eq!(context["key"]["fingerprint"], key["fingerprint"]);
    assert!(context["last_fetch"].is_string());
    let head = m.git_ok("seed/acme/context", &["rev-parse", "HEAD"]);
    assert_eq!(context["commit"], head.trim());
    assert!(m.path(&format!("{CLONE}/README")).is_file());
}

#[test]
fn sync_follows_the_remote_and_never_discards_work() {
    let m = with_context();
    let sync = || m.call("group.sync", sync_args());
    publish(&m, "second", false);
    publish(&m, "repo/file", false);
    // A folder like the clone of a project does not make the context one.
    assert_eq!(data(&sync())["projects"], json!([]));
    assert_eq!(projects(&m), Vec::<String>::new());
    assert!(m.path(&format!("{CLONE}/second")).is_file());

    m.write(&format!("{CLONE}/README"), "changed");
    failure(&sync(), "worktree_dirty", 1);
    m.git_ok(CLONE, &["checkout", "-q", "README"]);
    m.commit(CLONE, "local");
    failure(&sync(), "worktree_dirty", 1);
    assert!(m.path(&format!("{CLONE}/local")).is_file());
    m.git_ok(CLONE, &["reset", "-q", "--hard", "origin/main"]);

    // A history rewritten on the remote held nothing that was made here.
    m.git_ok("seed/acme/context", &["reset", "-q", "--hard", "HEAD~2"]);
    publish(&m, "third", true);
    data(&sync());
    assert!(m.path(&format!("{CLONE}/third")).is_file());
    assert!(!m.path(&format!("{CLONE}/second")).exists());

    // Another default branch.
    let bare = m.path("forge/acme/context.git").display().to_string();
    m.git_ok("seed/acme/context", &["switch", "-qc", "next"]);
    m.commit("seed/acme/context", "fourth");
    m.git_ok("seed/acme/context", &["push", "-q", &bare, "next"]);
    m.git_ok(
        "forge/acme/context.git",
        &["symbolic-ref", "HEAD", "refs/heads/next"],
    );
    data(&sync());
    assert!(m.path(&format!("{CLONE}/fourth")).is_file());
}

/// The remote rewrites its history, and the clone learns it outside `group.sync`: someone fetched
/// there, or a synchronisation stopped halfway.
fn rewrite_and_fetch(m: &Machine, file: &str) {
    m.git_ok("seed/acme/context", &["reset", "-q", "--hard", "HEAD~1"]);
    publish(m, file, true);
    let bare = m.path("forge/acme/context.git").display().to_string();
    let main = "+refs/heads/main:refs/remotes/origin/main";
    m.git_ok(CLONE, &["fetch", "-q", &bare, main]);
}

#[test]
fn after_a_rewrite_only_local_commits_count_as_work() {
    let m = with_context();
    let sync = || m.call("group.sync", sync_args());
    publish(&m, "second", false);
    data(&sync());
    // The commit of the clone left the remote, but it came from there.
    rewrite_and_fetch(&m, "third");
    data(&sync());
    assert!(m.path(&format!("{CLONE}/third")).is_file());

    // A commit made here did not.
    m.commit(CLONE, "local");
    rewrite_and_fetch(&m, "fourth");
    failure(&sync(), "worktree_dirty", 1);
    failure(
        &m.call("group.set", set("", Value::Null)),
        "worktree_dirty",
        1,
    );
    assert!(m.path(&format!("{CLONE}/local")).is_file());
}

#[test]
fn a_marker_changed_to_another_repository_is_not_followed() {
    let m = with_context();
    m.forge("acme/other", &["github-acme-other"]);
    let marker = "home/spillway/shop/.spillway-group";
    // What an agent could write, with a date that would win any comparison.
    let forged =
        "context = \"https://github.com/acme/other\"\nupdated_at = \"2999-01-01T00:00:00Z\"\n";
    m.write(marker, forged);
    data(&m.call(
        "repo.prepare",
        json!({"url": "https://github.com/acme/other"}),
    ));
    for cloned in [true, false] {
        let refused = failure(&m.call("group.sync", sync_args()), "invalid_request", 2);
        assert!(message(&refused).contains("another repository"));
        assert_eq!(m.path(CLONE).exists(), cloned);
        let _ = fs::remove_dir_all(m.path(CLONE));
    }
    assert_eq!(fs::read_to_string(m.path(marker)).unwrap(), forged);
    let missing = m.call("group.sync", json!({"name": "shop"}));
    failure(&missing, "invalid_request", 2);
}

#[test]
fn an_empty_context_repository_is_accepted() {
    let m = Machine::new();
    fs::create_dir_all(m.path("forge/acme/context.git")).unwrap();
    m.git_ok(
        "forge/acme/context.git",
        &["init", "-q", "--bare", "-b", "main"],
    );
    m.rewrite(&["github-acme-context"]);
    data(&m.call("group.set", set("", json!(CONTEXT))));
    data(&m.call("repo.prepare", json!({ "url": CONTEXT })));
    let sync = || data(&m.call("group.sync", sync_args()))["context"].clone();
    assert_eq!(sync()["commit"], Value::Null);

    fs::create_dir_all(m.path("seed/acme/context")).unwrap();
    m.git_ok("seed/acme/context", &["init", "-q", "-b", "main"]);
    publish(&m, "first", false);
    assert!(sync()["commit"].is_string());
    assert!(m.path(&format!("{CLONE}/first")).is_file());
}

#[test]
fn a_context_in_use_or_changed_is_not_replaced() {
    let m = with_context();
    m.forge("acme/demo", &["github-acme-demo"]);
    data(&m.call("repo.prepare", json!({"url": URL})));
    data(&m.call("repo.clone", json!({"url": URL})));
    data(&m.call("repo.move", json!({"project": "demo", "group": "shop"})));
    let workspace = "home/.local/state/spillway/workspaces/demo-fix.workspace";
    fs::create_dir_all(m.path("home/spillway/shop/demo/worktrees/demo-fix")).unwrap();
    m.write(workspace, "");
    let remove = || m.call("group.set", set("New", Value::Null));
    let used = failure(&remove(), "repo_in_use", 1);
    assert_eq!(used["details"]["workspaces"], json!(["demo-fix"]));
    // The description alone may change.
    data(&m.call("group.set", set("New", json!(CONTEXT))));

    fs::remove_file(m.path(workspace)).unwrap();
    m.write(&format!("{CLONE}/untracked"), "x");
    failure(&remove(), "worktree_dirty", 1);
    assert!(m.path(&format!("{CLONE}/untracked")).is_file());
    fs::remove_file(m.path(&format!("{CLONE}/untracked"))).unwrap();

    let key = groups(&m)[0]["context"]["key"]["fingerprint"].clone();
    assert!(key.is_string());
    let done = data(&remove());
    assert_eq!(done["removed_key"], key);
    assert_eq!(done["context"], Value::Null);
    assert!(!m.path(CLONE).exists());
    assert!(!m.path("home/.ssh/repos/github-acme-context").exists());
}

#[test]
fn a_key_used_elsewhere_stays() {
    let m = with_context();
    let key = "home/.ssh/repos/github-acme-context";
    // The same repository is a project too: removing one keeps the key of the other.
    data(&m.call("repo.clone", json!({ "url": CONTEXT })));
    data(&m.call("repo.remove", json!({"project": "context"})));
    assert!(m.path(key).exists());
    data(&m.call("repo.clone", json!({ "url": CONTEXT })));
    let done = data(&m.call("group.set", set("", Value::Null)));
    assert_eq!(done["removed_key"], Value::Null);
    assert!(m.path(key).exists());
}

#[test]
fn another_folder_at_the_place_of_the_context_is_left_alone() {
    let m = with_context();
    fs::remove_dir_all(m.path(CLONE)).unwrap();
    m.write(&format!("{CLONE}/notes"), "mine");
    failure(&m.call("group.sync", sync_args()), "clone_failed", 1);
    failure(
        &m.call("group.set", set("", Value::Null)),
        "worktree_dirty",
        1,
    );
    assert_eq!(
        fs::read_to_string(m.path(&format!("{CLONE}/notes"))).unwrap(),
        "mine"
    );
}
