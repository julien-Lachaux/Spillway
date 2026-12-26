//! End-to-end tests of `spillway env` and `spillway workspace`: a fake local `spillway-env`, a
//! fake `ssh` standing for the remote environments, a fake `ssh-keygen`, a throwaway home.
#![cfg(unix)]

#[path = "../../spillway-common/tests/support/executable.rs"]
mod executable;

use executable::write_executable;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::{json, Value};

const BIN: &str = env!("CARGO_BIN_EXE_spillway");
const REMOTE: &str = "agent@dev-server-1";
const PRINT: &str = "SHA256:fakefingerprint";

struct Home(tempfile::TempDir);

impl Home {
    fn new() -> Self {
        let home = Self(tempfile::tempdir().unwrap());
        // `answer <folder> <verb>`: what the environment of that folder says.
        home.program(
            "answer",
            "if [ \"$2\" = version ]; then cat \"$1/version\"; exit; fi\n\
             request=$(cat)\n\
             printf '%s\\n' \"$request\" >> \"$1/requests\"\n\
             command=$(printf '%s' \"$request\" | sed 's/.*\"command\":\"\\([^\"]*\\)\".*/\\1/')\n\
             cat \"$1/$command\" || exit 255\n\
             exit $(cat \"$1/$command.status\" 2>/dev/null || echo 0)",
        );
        home.program(
            "spillway-env",
            "exec \"$HOME/bin/answer\" \"$HOME/envs/local\" \"$1\"",
        );
        home.program(
            "ssh",
            "printf '%s\\n' \"$*\" >> \"$HOME/ssh.args\"\n\
             if [ \"$1\" = -G ]; then printf 'user agent\\nhostname 192.0.2.7\\nport 22\\n'; exit; fi\n\
             file= learn=\n\
             while [ \"$1\" = -a ] || [ \"$1\" = -x ] || [ \"$1\" = -T ]; do shift; done\n\
             while [ \"$1\" = -o ]; do\n\
             case \"$2\" in\n\
             UserKnownHostsFile=*) file=${2#*=}; file=${file#?}; file=${file%?} ;;\n\
             StrictHostKeyChecking=accept-new) learn=1 ;;\n\
             esac\n\
             shift 2\n\
             done\n\
             folder=\"$HOME/envs/$2\"\n\
             if [ \"$3\" = spillway-orchestrator ]; then folder=\"$folder/orchestrator\"; fi\n\
             if [ ! -d \"$folder\" ]; then echo \"ssh: no route to $2\" >&2; exit 255; fi\n\
             if [ -n \"$learn\" ]; then echo 'alias ssh-ed25519 AAAA' > \"$file\"; fi\n\
             exec \"$HOME/bin/answer\" \"$folder\" \"$4\"",
        );
        home.program("ssh-keygen", &format!("echo '256 {PRINT} alias (ED25519)'"));
        home.environment("local", "local", &["local-app"]);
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

    fn reply(&self, env: &str, command: &str, data: Value) {
        let line = json!({"ok": true, "contract": 1, "data": data});
        self.write(&format!("envs/{env}/{command}"), &format!("{line}\n"));
    }

    fn refuse(&self, env: &str, command: &str, code: &str, message: &str) {
        let line = json!({"ok": false, "contract": 1,
                          "error": {"code": code, "message": message, "details": {}}});
        self.write(&format!("envs/{env}/{command}"), &format!("{line}\n"));
        self.write(&format!("envs/{env}/{command}.status"), "1");
    }

    fn version(&self, env: &str, min: i64, max: i64) {
        let line = json!({"name":"spillway-env","version":"9.9.9",
                          "contract_min":min,"contract_max":max});
        self.write(&format!("envs/{env}/version"), &format!("{line}\n"));
    }

    fn environment(&self, env: &str, kind: &str, slugs: &[&str]) {
        self.version(env, 1, 1);
        let info = json!({
            "name": env, "kind": kind, "roles": ["dev", "runner"], "runner": null, "os": null,
            "engine": "podman", "version": "9.9.9", "domain": "localhost", "url_scheme": "http",
            "limits": {"max_workspaces": 4, "ceiling": null, "max_runs": 1, "runs_ceiling": 4,
                       "editable": true},
            "usage": {"workspaces": slugs.len()}, "auto_update": null, "update": null,
            "operator_set": true, "warnings": []
        });
        self.reply(env, "environment.info", info);
        let list: Vec<Value> = slugs.iter().map(|s| workspace(s)).collect();
        self.reply(env, "workspace.list", json!({ "workspaces": list }));
    }

    /// The command and arguments of every request an environment got.
    fn requests(&self, env: &str) -> Vec<(String, Value)> {
        self.read(&format!("envs/{env}/requests"))
            .lines()
            .map(|line| {
                let mut request: Value = serde_json::from_str(line).unwrap();
                let command = request["command"].as_str().unwrap().to_string();
                (command, request["args"].take())
            })
            .collect()
    }

    fn run_as(&self, args: &[&str], model: Option<&str>) -> Output {
        let mut command = Command::new(BIN);
        command
            .args(args)
            .env_clear()
            .env("HOME", self.0.path())
            .env("XDG_CONFIG_HOME", self.path("config"))
            .env("XDG_STATE_HOME", self.path("state"))
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.path("bin").display()),
            )
            .stdin(Stdio::null());
        if let Some(model) = model {
            command.env("SPILLWAY_MODEL", model);
        }
        command.output().expect("the binary runs")
    }

    fn run(&self, args: &[&str]) -> Output {
        self.run_as(args, None)
    }

    /// The remote environment, added.
    fn with_remote() -> Self {
        let home = Self::new();
        home.environment(REMOTE, "remote", &["remote-app"]);
        ok(&home.run(&["env", "add", "dev-server-1", REMOTE, "--fingerprint", PRINT]));
        home
    }

    fn unplug(&self) {
        fs::rename(
            self.path(&format!("envs/{REMOTE}")),
            self.path("envs/unplugged"),
        )
        .unwrap();
    }
}

fn workspace(slug: &str) -> Value {
    json!({"slug": slug, "project": "acme/demo", "branch": "fix/x", "worktree": "/w",
           "url": format!("http://{slug}.localhost"), "state": "running", "error": null,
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
fn fails(o: &Output, status: i32, expected: &str) {
    let said = text(&o.stderr);
    assert_eq!(o.status.code(), Some(status), "{said}");
    assert!(said.contains(expected), "{said}");
    assert!(o.stdout.is_empty(), "{}", text(&o.stdout));
}

#[test]
fn a_machine_is_added_only_with_its_confirmed_host_key() {
    let home = Home::new();
    home.environment(REMOTE, "remote", &[]);
    let add = |extra: &[&str]| {
        let mut args = vec!["env", "add", "dev-server-1", REMOTE];
        args.extend(extra);
        home.run(&args)
    };
    // No terminal: the fingerprint is shown and nothing is added.
    fails(&add(&[]), 1, PRINT);
    fails(
        &add(&["--fingerprint", "SHA256:other"]),
        1,
        "nothing was added",
    );
    assert_eq!(home.read("config/spillway/environments.toml"), "");
    assert_eq!(
        fs::read_dir(home.path("config/spillway/known_hosts.d"))
            .unwrap()
            .count(),
        0
    );
    ok(&add(&["--fingerprint", PRINT]));
    assert!(home
        .read("config/spillway/environments.toml")
        .contains("name = \"dev-server-1\""));
    assert!(home
        .read("config/spillway/known_hosts.d/dev-server-1")
        .contains("ssh-ed25519"));
    fails(&add(&["--fingerprint", PRINT]), 1, "already known");

    // Every later connection demands that key; the remote command is a constant.
    home.write("ssh.args", "");
    ok(&home.run(&["env", "ls"]));
    let calls = home.read("ssh.args");
    assert_eq!(calls.lines().count(), 3, "{calls}");
    for call in calls.lines() {
        // Nothing of the workstation is lent to the environment: no agent, no display, no port.
        assert!(call.starts_with("-a -x -T "), "{call}");
        for option in [
            "ClearAllForwardings=yes",
            "StrictHostKeyChecking=yes",
            "HostKeyAlias=spillway-dev-server-1",
            "GlobalKnownHostsFile=/dev/null",
            "ControlPath=none",
            "PreferredAuthentications=publickey",
            "ConnectTimeout=10",
        ] {
            assert!(call.contains(option), "{option}: {call}");
        }
        assert!(
            call.ends_with(&format!("-- {REMOTE} spillway-env version"))
                || call.ends_with(&format!("-- {REMOTE} spillway-env rpc")),
            "{call}"
        );
    }
}

#[test]
fn names_addresses_and_unreachable_machines_are_refused() {
    let home = Home::new();
    for (name, address, status) in [
        ("Dev", REMOTE, 2),
        ("local", REMOTE, 2),
        ("dev", "-oProxyCommand=id", 2),
        ("dev", "nowhere", 4),
        ("dev", "agent@nowhere", 4),
    ] {
        let o = home.run(&["env", "add", name, address, "--fingerprint", PRINT]);
        assert_eq!(o.status.code(), Some(status), "{name} {address}");
    }
    assert_eq!(home.read("config/spillway/environments.toml"), "");
}

#[test]
fn workspaces_of_every_environment_are_listed_and_kept_when_one_is_unreachable() {
    let home = Home::with_remote();
    let listed = ok(&home.run(&["workspace", "ls"])).to_string();
    assert!(
        listed.contains("local-app") && listed.contains("remote-app"),
        "{listed}"
    );

    home.unplug();
    let o = home.run(&["workspace", "ls"]);
    let listed = ok(&o);
    let row = listed.lines().find(|l| l.contains("remote-app")).unwrap();
    assert!(row.contains("stale, last read 2"), "{row}");
    assert!(text(&o.stderr).contains("dev-server-1: unreachable"));

    let json: Value = serde_json::from_str(ok(&home.run(&["workspace", "ls", "--json"]))).unwrap();
    assert_eq!(json["environments"][1]["status"], "stale");
    assert_eq!(
        json["environments"][1]["workspaces"][0]["slug"],
        "remote-app"
    );
    let env = ok(&home.run(&["env", "ls"])).to_string();
    assert!(env.contains("stale") && env.contains("dev,runner"), "{env}");
    assert!(ok(&home.run(&["env", "info", "dev-server-1"])).contains("STATE           stale"));
}

#[test]
fn an_environment_never_read_is_not_shown_as_empty() {
    let home = Home::with_remote();
    assert!(!home.path("state").exists(), "adding reads nothing to keep");
    home.unplug();
    let o = home.run(&["workspace", "ls", "--env", "dev-server-1"]);
    let listed = ok(&o);
    assert!(
        listed.contains("dev-server-1") && listed.contains("never read"),
        "{listed}"
    );
}

#[test]
fn an_incompatible_contract_blocks_every_action() {
    let home = Home::new();
    home.environment(REMOTE, "remote", &[]);
    home.version(REMOTE, 2, 3);
    let o = home.run(&["env", "add", "dev-server-1", REMOTE, "--fingerprint", PRINT]);
    ok(&o);
    assert!(text(&o.stderr).contains("update the spillway client"));
    for args in [
        &["workspace", "up", "acme/demo", "x", "--env", "dev-server-1"][..],
        &["workspace", "down", "s", "--env", "dev-server-1"],
        &["env", "set-roles", "dev-server-1", "dev"],
        &["env", "set-limit", "dev-server-1", "--max-runs", "2"],
    ] {
        fails(&home.run(args), 3, "incompatible");
    }
    assert_eq!(home.read(&format!("envs/{REMOTE}/requests")), "");
    assert!(ok(&home.run(&["env", "ls"])).contains("incompatible"));
}

#[test]
fn up_and_down_act_on_the_chosen_environment() {
    let home = Home::with_remote();
    for env in ["local", REMOTE] {
        let name = if env == "local" {
            "local"
        } else {
            "dev-server-1"
        };
        let events = json!({"event":"step","step":"hook","message":"running\u{1b}[2J"});
        let result = json!({"ok":true,"contract":1,"data":workspace("new-app")});
        home.write(
            &format!("envs/{env}/workspace.up"),
            &format!("{events}\n{result}\n"),
        );
        home.reply(env, "workspace.down", json!({}));
        let branch = "fix/$(id); x";
        let o = home.run(&["workspace", "up", "acme/demo", branch, "--env", name]);
        assert_eq!(ok(&o), "new-app running http://new-app.localhost\n");
        // Marked as the words of the environment.
        assert!(text(&o.stderr).contains("environment | running\\u{1b}[2J"));
        ok(&home.run(&["workspace", "down", "new-app", "--force", "--env", name]));
        let asked = home.requests(env);
        for expected in [
            (
                "workspace.up",
                json!({"repo": "acme/demo", "branch": branch}),
            ),
            ("workspace.down", json!({"slug": "new-app", "force": true})),
        ] {
            assert!(
                asked.contains(&(expected.0.into(), expected.1)),
                "{asked:?}"
            );
        }
    }
    // Nothing typed reaches the remote command line.
    assert!(!home.read("ssh.args").contains("acme"));
    fails(&home.run(&["workspace", "up", "a", "b"]), 2, "--env");
}

#[test]
fn a_refusal_keeps_its_code_and_message() {
    let home = Home::with_remote();
    home.refuse(
        REMOTE,
        "workspace.down",
        "worktree_dirty",
        "uncommitted changes",
    );
    fails(
        &home.run(&["workspace", "down", "s", "--env", "dev-server-1"]),
        1,
        "uncommitted changes (worktree_dirty)",
    );
    home.unplug();
    fails(
        &home.run(&["workspace", "down", "s", "--env", "dev-server-1"]),
        4,
        "unreachable",
    );
}

#[test]
fn limits_and_roles_are_requested_from_the_environment() {
    let home = Home::with_remote();
    home.reply("local", "environment.request-limit", json!({"limits": {}}));
    home.reply(REMOTE, "environment.request-roles", json!({}));
    ok(&home.run(&["env", "set-limit", "local", "--max-workspaces", "16"]));
    fails(
        &home.run(&["env", "set-limit", "local", "--max-workspaces", "17"]),
        2,
        "from 1 to 16",
    );
    ok(&home.run(&["env", "set-roles", "dev-server-1", "dev,runner"]));
    fails(
        &home.run(&["env", "set-roles", "dev-server-1", "sensei"]),
        2,
        "roles are",
    );
    let roles = json!({"roles": ["dev", "runner"]});
    assert!(home
        .requests(REMOTE)
        .contains(&("environment.request-roles".into(), roles)));
}

#[test]
fn a_local_spillway_env_that_is_remote_judges_the_limit_itself() {
    let home = Home::new();
    home.environment("local", "remote", &[]);
    home.reply("local", "environment.request-limit", json!({"request": {}}));
    ok(&home.run(&["env", "set-limit", "local", "--max-workspaces", "17"]));
    let limit = json!({"max_workspaces": 17});
    assert!(home
        .requests("local")
        .contains(&("environment.request-limit".into(), limit)));
}

#[test]
fn the_message_of_ssh_has_no_carriage_return() {
    let home = Home::new();
    // ssh ends its own messages with CR LF.
    home.program(
        "ssh",
        "if [ \"$1\" = -G ]; then printf 'user a\\nhostname h\\nport 22\\n'; exit; fi\n\
         printf 'ssh: no route to host\\r\\n' >&2\nexit 255",
    );
    let o = home.run(&["env", "add", "dev-server-1", REMOTE, "--fingerprint", PRINT]);
    fails(&o, 4, "no route to host");
    let said = text(&o.stderr);
    assert!(said.ends_with("no route to host\n"), "{said:?}");
}

#[test]
fn an_agent_cannot_change_the_environments_or_force() {
    let home = Home::with_remote();
    let model = Some("acme/m@1");
    for args in [
        &["env", "rm", "dev-server-1"][..],
        &["env", "add", "other", REMOTE, "--fingerprint", PRINT],
        &["env", "set-roles", "dev-server-1", "dev"],
        &["workspace", "down", "s", "--force", "--env", "local"],
    ] {
        fails(&home.run_as(args, model), 1, "only the operator");
    }
}

#[test]
fn removing_an_environment_erases_nothing_on_it() {
    let home = Home::with_remote();
    ok(&home.run(&["workspace", "ls"]));
    home.write("ssh.args", "");
    ok(&home.run(&["env", "rm", "dev-server-1"]));
    assert_eq!(home.read("ssh.args"), "");
    for gone in [
        "config/spillway/known_hosts.d/dev-server-1",
        "state/spillway/client/dev-server-1.json",
    ] {
        assert!(!home.path(gone).exists(), "{gone}");
    }
    assert!(!ok(&home.run(&["env", "ls"])).contains("dev-server-1"));
}

#[test]
fn the_weekly_review_checks_the_confirmed_key_and_bare_destinations_still_work() {
    let home = Home::with_remote();
    home.write(
        "config/spillway/routing.toml",
        "format = 1\n[[levels]]\nnumber = 1\nmeaning = \"l\"\n\
         [[models]]\nid = \"acme/m@1\"\nprovider = \"acme\"\naccess = \"free\"\nlevel = 1\n\
         validation = true\n",
    );
    let list = home.read("config/spillway/environments.toml");
    home.write(
        "config/spillway/environments.toml",
        &list.replace("[\n", "[\n  \"bare-one\",\n"),
    );
    // A bare destination is not acted on, only named.
    assert!(ok(&home.run(&["env", "ls"])).contains("unconfirmed"));
    home.write("ssh.args", "");
    home.run(&["routing", "review"]);
    let calls = home.read("ssh.args");
    let call = |to: &str| {
        calls
            .lines()
            .find(|l| l.contains(&format!("-- {to} ")))
            .unwrap_or_else(|| panic!("{to}: {calls}"))
    };
    assert!(call(REMOTE).contains("StrictHostKeyChecking=yes"));
    assert!(!call("bare-one").contains("StrictHostKeyChecking"));
}

#[test]
fn a_malformed_answer_does_not_panic_and_json_escapes_controls() {
    let home = Home::with_remote();
    let mut hostile = workspace("new-app");
    hostile["url"] = json!("http://a\u{9b}2J\u{202e}b");
    home.reply(REMOTE, "workspace.list", json!({"workspaces": [hostile]}));
    let o = home.run(&["workspace", "ls", "--json"]);
    let out = ok(&o);
    assert!(!out.contains(['\u{9b}', '\u{202e}']), "{out:?}");
    let listed: Value = serde_json::from_str(out).expect("still the same JSON");
    assert!(listed.to_string().contains('\u{9b}'));

    home.reply(REMOTE, "workspace.up", workspace("new-app"));
    home.reply(REMOTE, "workspace.list", json!([]));
    let o = home.run(&["workspace", "up", "acme/demo", "x", "--env", "dev-server-1"]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
}

/// The releases GitHub lists, for a fake `curl`.
fn releases(home: &Home, tags: &[&str]) {
    let list: Vec<Value> = tags
        .iter()
        .map(|t| json!({"tag_name": t, "draft": false, "prerelease": false}))
        .collect();
    home.write("releases.json", &json!(list).to_string());
    home.program(
        "curl",
        "printf '%s\\n' \"$*\" >> \"$HOME/curl.args\"\ncat \"$HOME/releases.json\"",
    );
}

/// `program environment -> version, state` of a `--json` answer.
fn standings(o: &Output) -> Vec<String> {
    let value: Value = serde_json::from_str(ok(o)).unwrap();
    let text = |v: &Value| v.as_str().unwrap_or("-").to_string();
    let programs = value["programs"].as_array().unwrap().iter();
    programs
        .map(|p| {
            [&p["program"], &p["environment"], &p["version"], &p["state"]]
                .map(text)
                .join(" ")
        })
        .collect()
}

#[test]
fn versions_say_what_a_newer_release_would_change() {
    let home = Home::with_remote();
    let own = env!("CARGO_PKG_VERSION");
    releases(&home, &["v9.9.9", "v10.0.0", "v11.0.0-rc.1"]);
    let mut info: Value =
        serde_json::from_str(&home.read(&format!("envs/{REMOTE}/environment.info"))).unwrap();
    info["data"]["roles"] = json!(["dev", "orchestrator"]);
    home.reply(REMOTE, "environment.info", info["data"].take());
    let orchestrator = json!({"name": "spillway-orchestrator", "version": "10.0.0",
                              "contract_min": 1, "contract_max": 1});
    home.write(
        &format!("envs/{REMOTE}/orchestrator/version"),
        &format!("{orchestrator}\n"),
    );
    let o = home.run(&["env", "versions", "--json"]);
    assert_eq!(
        standings(&o),
        [
            format!("spillway local {own} update-available"),
            "spillway-env local 9.9.9 update-available".into(),
            "spillway-env dev-server-1 9.9.9 update-available".into(),
            "spillway-orchestrator dev-server-1 10.0.0 up-to-date".into(),
        ]
    );
    assert!(ok(&o).contains("\"10.0.0\""));
    let o = home.run(&["env", "versions"]);
    assert!(ok(&o).starts_with("latest release: 10.0.0\n"), "{}", ok(&o));
    // One public address, no account.
    let asked = home.read("curl.args");
    assert!(asked.contains("https://api.github.com/repos/"), "{asked}");
    assert!(!asked.to_lowercase().contains("authorization"), "{asked}");
    // Only versions and roles were read.
    let requests = home.requests(REMOTE);
    let last = &requests[requests.len() - 2..];
    assert!(
        last.iter().all(|(c, _)| c == "environment.info"),
        "{last:?}"
    );
}

#[test]
fn versions_are_still_listed_without_github_or_an_environment() {
    let home = Home::with_remote();
    ok(&home.run(&["env", "ls"]));
    releases(&home, &[]);
    let o = home.run(&["env", "versions"]);
    assert!(ok(&o).starts_with("latest release: none published\n"));

    home.program("curl", "echo 'curl: (6) no such host' >&2; exit 6");
    home.version("local", 7, 8);
    home.unplug();
    let o = home.run(&["env", "versions", "--json"]);
    assert_eq!(
        standings(&o)[1..],
        [
            "spillway-env local 9.9.9 incompatible",
            "spillway-env dev-server-1 - unknown",
        ]
    );
    let said = text(&o.stderr);
    for expected in ["no such host", "update the spillway client", "unreachable"] {
        assert!(said.contains(expected), "{expected}: {said}");
    }
    let value: Value = serde_json::from_str(ok(&o)).unwrap();
    assert!(value["latest"].is_null() && value["latest_error"].is_string());
    fails(&home.run(&["env", "versions", "x"]), 2, "unknown command");
}
