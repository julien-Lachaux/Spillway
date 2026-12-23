//! End-to-end tests of `spillway github` and `spillway project` against a fake GitHub: `curl`,
//! `secret-tool`, `git`, `spillway-project` and `spillway-env` are all fakes. No network.
#![cfg(target_os = "linux")]

#[path = "../../spillway-common/tests/support/executable.rs"]
mod executable;

use executable::write_executable;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::{json, Value};

const BIN: &str = env!("CARGO_BIN_EXE_spillway");
const TOKEN: &str = "gho_SECRETSECRET123";
const DEPLOY: [&str; 5] = ["project", "deploy", "acme/demo", "--env", "local"];

struct Home(tempfile::TempDir);

impl Home {
    fn new() -> Self {
        let home = Self(tempfile::tempdir().unwrap());
        // Each call is answered by the file of its method and path; the status by `.status`.
        home.program(
            "curl",
            "printf '%s\\n' \"$*\" >> \"$HOME/curl.args\"\n\
             config=$(cat)\n\
             printf '%s\\n' \"$config\" >> \"$HOME/curl.config\"\n\
             url=$(printf '%s\\n' \"$config\" | sed -n 's/^url = \"https:\\/\\/\\(.*\\)\"$/\\1/p')\n\
             method=GET\n\
             case \"$config\" in *data-binary*) method=POST ;; esac\n\
             name=$(printf '%s %s' \"$method\" \"${url%%\\?*}\" | tr ' /' '__')\n\
             if [ -f \"$HOME/github/$name\" ]; then\n\
             cat \"$HOME/github/$name\"; printf '\\n'\n\
             cat \"$HOME/github/$name.status\" 2>/dev/null || printf 200\n\
             else printf '{\"message\":\"Not Found\"}\\n404'; fi",
        );
        home.program(
            "secret-tool",
            "printf '%s\\n' \"$*\" >> \"$HOME/keychain.args\"\n\
             case \"$1\" in\n\
             store) cat > \"$HOME/keychain\" ;;\n\
             lookup) cat \"$HOME/keychain\" 2>/dev/null ;;\n\
             clear) rm -f \"$HOME/keychain\" ;;\n\
             esac",
        );
        home.program(
            "git",
            "printf '%s\\n' \"$*\" >> \"$HOME/git.args\"\n\
             case \"$*\" in\n\
             *\" clone \"*) for last; do :; done; mkdir -p \"$last\" ;;\n\
             *\" push \"*) if [ -f \"$HOME/protected\" ]; then\n\
             echo 'remote: error: GH006: Protected branch update failed' >&2; exit 1; fi ;;\n\
             esac",
        );
        home.program(
            "spillway-project",
            "printf '%s\\n' \"$*\" >> \"$HOME/project.args\"",
        );
        home.program(
            "spillway-env",
            "if [ \"$1\" = version ]; then\n\
             echo '{\"name\":\"spillway-env\",\"version\":\"1.0.0\",\"contract_min\":1,\"contract_max\":1}'\n\
             exit; fi\n\
             request=$(cat)\n\
             printf '%s\\n' \"$request\" >> \"$HOME/requests\"\n\
             command=$(printf '%s' \"$request\" | sed 's/.*\"command\":\"\\([^\"]*\\)\".*/\\1/')\n\
             cat \"$HOME/env/$command\" || exit 255\n\
             exit $(cat \"$HOME/env/$command.status\" 2>/dev/null || echo 0)",
        );
        home.api("GET api.github.com/user", 200, json!({"login": "octo"}));
        home.api(
            "GET api.github.com/repos/acme/demo",
            200,
            json!({"permissions": {"admin": true}}),
        );
        home.env("repo.prepare", key(true));
        home.env("repo.clone", repository(true));
        home.env("workspace.up", workspace());
        home.env("workspace.list", json!({"workspaces": []}));
        home
    }

    fn linked() -> Self {
        let home = Self::new();
        home.write("keychain", TOKEN);
        home
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.0.path().join(relative)
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.path(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.path(relative)).unwrap_or_default()
    }

    fn program(&self, name: &str, body: &str) {
        let file = self.path(&format!("bin/{name}"));
        write_executable(&file, &format!("#!/bin/sh\n{body}\n"));
    }

    fn api(&self, call: &str, status: u16, body: Value) {
        let name = call.replace([' ', '/'], "_");
        self.write(&format!("github/{name}"), &body.to_string());
        self.write(&format!("github/{name}.status"), &status.to_string());
    }

    fn env(&self, command: &str, data: Value) {
        let line = json!({"ok": true, "contract": 1, "data": data});
        self.write(&format!("env/{command}"), &format!("{line}\n"));
    }

    fn run(&self, args: &[&str]) -> Output {
        let o = Command::new(BIN)
            .args(args)
            .env_clear()
            .env("HOME", self.0.path())
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.path("bin").display()),
            )
            .stdin(Stdio::null())
            .output()
            .expect("the binary runs");
        // The token is nowhere but in the keychain and on the input of curl.
        for bytes in [&o.stdout, &o.stderr] {
            assert!(!String::from_utf8_lossy(bytes).contains(TOKEN));
        }
        for file in [
            "curl.args",
            "keychain.args",
            "git.args",
            "project.args",
            "requests",
            ".local/state/spillway/client/deployments.json",
        ] {
            assert!(!self.read(file).contains(TOKEN), "{file}");
        }
        o
    }
}

fn key(read: bool) -> Value {
    json!({"project": "demo", "public_key": "ssh-ed25519 AAAAfake title",
           "fingerprint": "SHA256:fake", "key_title": "spillway-agent@box", "read": read})
}

fn repository(read: bool) -> Value {
    json!({"project": "demo", "forge": "github.com", "dir": "/d", "remote": "github/acme/demo",
           "default_branch": "main", "key": {"fingerprint": "SHA256:fake", "read": read,
           "write": true}, "has_up_command": true, "min_version": null, "last_fetch": null})
}

fn workspace() -> Value {
    json!({"slug": "demo-first-workspace", "project": "demo", "branch": "first-workspace",
           "worktree": "/w", "url": "http://demo.localhost", "state": "running", "error": null,
           "containers": {"running": 1, "total": 1}, "warnings": [],
           "created_at": "2026-12-22T10:00:00Z", "created_by": "operator"})
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).expect("UTF-8")
}

#[track_caller]
fn ok(o: &Output) -> &str {
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    text(&o.stdout)
}

#[track_caller]
fn fails(o: &Output, expected: &str) {
    let said = text(&o.stderr);
    assert_eq!(o.status.code(), Some(1), "{said}");
    assert!(said.contains(expected), "{said}");
}

#[test]
fn the_device_flow_links_checks_and_unlinks() {
    let home = Home::new();
    fails(&home.run(&["github", "status"]), "not linked");
    home.api(
        "POST github.com/login/device/code",
        200,
        json!({"device_code": "d", "user_code": "ABCD-1234", "interval": 1,
               "verification_uri": "https://github.com/login/device"}),
    );
    home.api(
        "POST github.com/login/oauth/access_token",
        200,
        json!({"access_token": TOKEN}),
    );
    let o = home.run(&["github", "link", "--client-id", "Iv1.abc"]);
    assert_eq!(ok(&o), "linked as octo\n");
    assert!(text(&o.stderr).contains("ABCD-1234"));
    assert_eq!(home.read("keychain"), TOKEN);
    assert!(home.read("curl.config").contains(TOKEN));
    ok(&home.run(&["github", "status"]));
    home.api(
        "GET api.github.com/user",
        401,
        json!({"message": "Bad credentials"}),
    );
    fails(&home.run(&["github", "status"]), "no longer accepts");
    home.program("secret-tool", "echo 'no keyring' >&2; exit 1");
    fails(&home.run(&["github", "unlink"]), "not erased");
    home.program(
        "secret-tool",
        "case \"$1\" in clear) rm -f \"$HOME/keychain\" ;; lookup) cat \"$HOME/keychain\" 2>/dev/null ;; esac",
    );
    ok(&home.run(&["github", "unlink"]));
    assert!(!home.path("keychain").exists());
}

#[test]
fn repositories_say_whether_they_have_spillway() {
    let home = Home::linked();
    home.api(
        "GET api.github.com/user/repos",
        200,
        json!([{"full_name": "acme/demo", "private": true},
               {"full_name": "acme/other", "private": false}]),
    );
    home.api(
        "GET api.github.com/repos/acme/demo/contents/.spillway",
        200,
        json!([]),
    );
    let listed: Value =
        serde_json::from_str(ok(&home.run(&["github", "repos", "--json"]))).unwrap();
    assert_eq!(listed["repositories"][0]["spillway"], true);
    assert_eq!(listed["repositories"][1]["spillway"], false);
}

#[test]
fn a_project_is_adopted_cloned_and_started() {
    let home = Home::linked();
    let o = home.run(&DEPLOY);
    assert!(ok(&o).contains("http://demo.localhost"));
    assert!(home.read("project.args").starts_with("init --version "));
    let git = home.read("git.args");
    assert!(git.contains("clone") && git.contains("git@github.com:acme/demo.git"));
    for line in git.lines() {
        assert!(line.starts_with("-c core.hooksPath=/dev/null "), "{line}");
    }
    let requests = home.read("requests");
    for command in ["repo.prepare", "repo.clone", "workspace.up"] {
        assert!(requests.contains(command), "{command}");
    }
    assert!(ok(&home.run(&["project", "ls"])).contains("deployed"));
    // A clone of a private repository may stay there.
    let adopt = fs::metadata(home.path(".local/state/spillway/client/adopt")).unwrap();
    let mode = std::os::unix::fs::PermissionsExt::mode(&adopt.permissions());
    assert_eq!(mode & 0o777, 0o700);
}

#[test]
fn an_adopted_repository_is_only_deployed() {
    let home = Home::linked();
    home.api(
        "GET api.github.com/repos/acme/demo/contents/.spillway/lock.toml",
        200,
        json!({}),
    );
    ok(&home.run(&DEPLOY));
    assert_eq!(home.read("git.args"), "");
    assert_eq!(home.read("project.args"), "");
}

#[test]
fn a_deployment_stops_at_the_key_and_is_resumed() {
    let home = Home::linked();
    home.env("repo.prepare", key(false));
    let o = home.run(&DEPLOY);
    fails(&o, "does not accept the key yet");
    assert!(text(&o.stderr).contains("https://github.com/acme/demo/settings/keys/new"));
    assert!(text(&o.stderr).contains("ssh-ed25519 AAAAfake"));
    assert!(!home.read("requests").contains("repo.clone"));
    assert!(ok(&home.run(&["project", "ls"])).contains("incomplete, next step: key"));
    home.env("repo.prepare", key(true));
    ok(&home.run(&DEPLOY));
}

#[test]
fn each_refusal_is_explained() {
    let home = Home::linked();
    home.write("protected", "");
    fails(&home.run(&DEPLOY), "the default branch is protected");
    fs::remove_file(home.path("protected")).unwrap();

    let refusal = json!({"ok": false, "contract": 1, "error":
        {"code": "hook_failed", "message": "up exited with status 1", "details": {}}});
    home.write("env/workspace.up", &format!("{refusal}\n"));
    home.write("env/workspace.up.status", "1");
    fails(&home.run(&DEPLOY), "the first workspace does not start");
    assert!(ok(&home.run(&["project", "ls"])).contains("next step: workspace"));

    home.api(
        "GET api.github.com/repos/acme/demo",
        200,
        json!({"permissions": {"admin": false}}),
    );
    fails(&home.run(&DEPLOY), "no administration right");

    home.api(
        "POST api.github.com/user/repos",
        422,
        json!({"message": "Repository creation failed.",
               "errors": [{"message": "name already exists on this account"}]}),
    );
    fails(
        &home.run(&["project", "create", "taken", "--env", "local"]),
        "name already exists",
    );
}

#[test]
fn a_new_repository_is_private_by_default() {
    let home = Home::linked();
    home.api("POST api.github.com/user/repos", 201, json!({}));
    home.api(
        "GET api.github.com/repos/octo/fresh",
        200,
        json!({"permissions": {"admin": true}}),
    );
    ok(&home.run(&["project", "create", "fresh", "--env", "local"]));
    assert!(home.read("curl.config").contains(r#"\"private\":true"#));
}

#[test]
fn the_state_of_a_deploy_key_is_told_and_it_can_be_rotated() {
    let home = Home::linked();
    let args = ["project", "key", "acme/demo", "--env", "local"];
    home.env("repo.list", json!({"repositories": []}));
    assert_eq!(ok(&home.run(&args)), "absent\n");
    home.env("repo.list", json!({"repositories": [repository(true)]}));
    for (read, state) in [(true, "active\n"), (false, "revoked\n")] {
        home.env("repo.check", repository(read));
        assert_eq!(ok(&home.run(&args)), state);
    }
    let mut rotated = key(false);
    rotated["old_fingerprint"] = json!("SHA256:old");
    home.env("repo.prepare", rotated);
    let mut with_rotate = args.to_vec();
    with_rotate.push("--rotate");
    let o = home.run(&with_rotate);
    ok(&o);
    assert!(text(&o.stderr).contains("SHA256:old"));
    assert!(home.read("requests").contains("\"rotate\":true"));
}
