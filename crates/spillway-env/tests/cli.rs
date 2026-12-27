//! End-to-end tests of `spillway-env`, run against the built binary on a throwaway machine: a
//! temporary `/`, home folder and programs (engine, git, systemctl, runq-remote). No real
//! container, service or setting is touched.
//!
//! The test seams only exist in debug builds, and so do these tests.
#![cfg(all(unix, debug_assertions))]

#[path = "../../spillway-common/tests/support/executable.rs"]
mod executable;

use executable::write_executable;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::{json, Value};
use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_spillway-env");
const VERSION: &str = env!("CARGO_PKG_VERSION");
const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../spillway-engine/tests/fixtures"
);

const SETTINGS: &str = "SPILLWAY_ENV_NAME=dev-server-1\nSPILLWAY_DEV_DOMAIN=dev.example.com\n\
                        SPILLWAY_OPERATOR=Jane Doe\n";
const SETTINGS_FILE: &str = "etc/spillway/environment.conf";

struct Machine {
    dir: TempDir,
}

impl Machine {
    /// A remote environment on which everything works.
    fn new() -> Self {
        let m = Self::bare();
        m.write(&format!("root/{SETTINGS_FILE}"), SETTINGS);
        m.write(
            "root/etc/os-release",
            "PRETTY_NAME=\"Demo Linux 1\"\nID=demo\n",
        );
        m.write(
            "root/proc/stat",
            "cpu  10 0 10 80 0 0 0 0\ncpu0 5 0 5 40 0 0 0 0\ncpu1 5 0 5 40 0 0 0 0\n",
        );
        m.write(
            "root/proc/meminfo",
            "MemTotal: 4000 kB\nMemAvailable: 3000 kB\n",
        );
        let folder = m.path("root/var/lib/spillway/operator");
        fs::create_dir_all(&folder).unwrap();
        for folder in [&folder, folder.parent().unwrap()] {
            fs::set_permissions(folder, fs::Permissions::from_mode(0o755)).unwrap();
        }
        // What belongs to root is trusted whoever the operator is.
        let uid = fs::metadata(&folder).unwrap().uid().max(1);
        let account = format!("spillway-operator:x:{uid}:1::/home/o:/bin/sh\n");
        m.write("root/etc/passwd", &account);
        m.engine("edge");
        m.program("systemctl", "exit 0");
        m.program(
            "git",
            "case \"$*\" in *useConfigOnly*) echo true ;; *) echo agent@example.com ;; esac",
        );
        m
    }

    fn bare() -> Self {
        let m = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        for folder in ["root", "home", "programs"] {
            fs::create_dir(m.path(folder)).unwrap();
        }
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

    /// An engine answering as Podman does, with one network.
    fn engine(&self, network: &str) {
        self.program(
            "engine",
            &format!(
                "case \"$1\" in\n\
                 version) cat '{FIXTURES}/version.json' ;;\n\
                 info) cat '{FIXTURES}/info.json' ;;\n\
                 network) echo '[{{\"name\":\"{network}\"}}]' ;;\n\
                 *) exit 1 ;;\nesac"
            ),
        );
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(BIN);
        command
            .args(args)
            .env_clear()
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
        self.command(args).output().expect("the binary runs")
    }

    fn rpc(&self, request: &[u8]) -> Output {
        feed(self.command(&["rpc"]), request)
    }

    fn call(&self, command: &str) -> Output {
        self.rpc(format!(r#"{{"contract":1,"command":"{command}"}}"#).as_bytes())
    }
}

fn feed(mut command: Command, input: &[u8]) -> Output {
    let mut child = command.stdin(Stdio::piped()).spawn().unwrap();
    // The binary may stop reading before the end of an oversized request.
    let _ = child.stdin.take().unwrap().write_all(input);
    child.wait_with_output().unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).expect("stdout is UTF-8")
}

fn stderr(o: &Output) -> String {
    String::from_utf8(o.stderr.clone()).expect("stderr is UTF-8")
}

/// The one result line of stdout.
fn reply(o: &Output) -> Value {
    let text = stdout(o);
    assert_eq!(text.lines().count(), 1, "one line: {text:?} {}", stderr(o));
    serde_json::from_str(&text).expect("JSON")
}

#[track_caller]
fn data(o: &Output) -> Value {
    let reply = reply(o);
    assert_eq!(o.status.code(), Some(0), "{reply}");
    assert_eq!(
        (&reply["ok"], &reply["contract"]),
        (&json!(true), &json!(1))
    );
    reply["data"].clone()
}

#[track_caller]
fn failure(o: &Output, code: &str, status: i32) -> Value {
    let reply = reply(o);
    assert_eq!(o.status.code(), Some(status), "{reply}");
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"]["code"], code, "{reply}");
    reply["error"].clone()
}

fn check<'a>(report: &'a Value, id: &str) -> Option<&'a Value> {
    report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == id)
}

fn failed(report: &Value) -> Vec<&str> {
    report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["ok"] == false)
        .map(|c| c["id"].as_str().unwrap())
        .collect()
}

// --- Entry points -----------------------------------------------------------

#[test]
fn the_gate_gives_the_key_of_an_orchestrator_its_own_commands_only() {
    let machine = Machine::new();
    let gate = |asked: Option<&str>, command: &str, actor: &str| {
        let mut gate = machine.command(&["gate", "orchestrator", "demo"]);
        if let Some(asked) = asked {
            gate.env("SSH_ORIGINAL_COMMAND", asked);
        }
        let request = json!({"contract": 1, "command": command, "actor": actor});
        feed(gate, request.to_string().as_bytes())
    };
    let rpc = Some("spillway-env rpc");
    let info = data(&gate(rpc, "environment.info", "orchestrator"));
    assert_eq!(info["name"], "dev-server-1");
    let version = gate(Some("spillway-env version"), "", "");
    assert!(version.status.success());
    assert!(stdout(&version).contains("contract_min"));

    failure(
        &gate(rpc, "environment.info", "operator"),
        "not_permitted",
        1,
    );
    failure(
        &gate(rpc, "project.approve", "orchestrator"),
        "not_permitted",
        1,
    );
    failure(&gate(Some("sh -c id"), "", ""), "not_permitted", 1);
    // A line of authorized_keys that names no project opens nothing.
    failure(
        &machine.run(&["gate", "orchestrator"]),
        "invalid_request",
        2,
    );
    failure(
        &gate(None, "environment.info", "orchestrator"),
        "not_permitted",
        1,
    );
}

#[test]
fn version_flag_prints_the_shared_workspace_version() {
    for flag in ["--version", "-V"] {
        let o = Machine::bare().run(&[flag]);
        assert!(o.status.success(), "{flag}");
        assert_eq!(stdout(&o), format!("spillway-env {VERSION}\n"));
        assert!(o.stderr.is_empty());
    }
}

#[test]
fn version_needs_no_configuration_and_is_one_frozen_line() {
    let line = format!(
        "{{\"contract_max\":1,\"contract_min\":1,\"name\":\"spillway-env\",\"version\":\"{VERSION}\"}}"
    );
    let expected: Value = serde_json::from_str(&line).unwrap();
    // Nothing at all: no environment variable, no home.
    let o = Command::new(BIN)
        .arg("version")
        .env_clear()
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(reply(&o), expected);
    assert!(o.stderr.is_empty());

    let m = Machine::bare();
    assert_eq!(reply(&m.run(&["version"])), expected);
    // The frozen line stays itself, with or without `--json`.
    assert_eq!(reply(&m.run(&["version", "--json"])), expected);
    assert_eq!(data(&m.call("version")), expected);
}

#[test]
fn help_goes_to_stdout_and_lists_every_command() {
    for args in [&["--help"][..], &["-h"], &["help"], &[]] {
        let o = Machine::bare().run(args);
        assert_eq!(o.status.code(), Some(0), "{args:?}");
        let out = stdout(&o);
        assert!(out.starts_with("spillway-env: "), "{out}");
        for command in [
            "environment info",
            "environment check",
            "environment stats",
            "version",
            "rpc",
        ] {
            assert!(out.contains(&format!("\n  {command}")), "{command}");
        }
        assert!(o.stderr.is_empty());
    }
}

#[test]
fn wrong_command_lines_exit_2() {
    let m = Machine::new();
    for args in [
        &["no-such-command"][..],
        &["workspace"],
        &["log", "list"],
        &["environment", "info", "extra"],
        &["environment", "info", "--force"],
        &["environment", "info", "--actor", "root"],
    ] {
        let o = m.run(args);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(o.stdout.is_empty(), "{args:?}: nothing on stdout");
        assert!(stderr(&o).starts_with("spillway-env: error: "), "{args:?}");
    }
    let error = failure(&m.run(&["log", "list", "--json"]), "unknown_command", 2);
    assert!(error["message"]
        .as_str()
        .unwrap()
        .contains("not implemented"));
}

#[test]
fn it_refuses_to_run_as_root() {
    let m = Machine::new();
    for args in [
        &["environment", "info", "--json"][..],
        &["environment", "check", "--json"],
        &["environment", "stats", "--json"],
        &["rpc"],
    ] {
        let mut command = m.command(args);
        command.env("SPILLWAY_TEST_UID", "0");
        let request = br#"{"contract":1,"command":"environment.info"}"#;
        failure(&feed(command, request), "not_permitted", 1);
    }
    let mut command = m.command(&["environment", "info"]);
    let o = command.env("SPILLWAY_TEST_UID", "0").output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(o.stdout.is_empty() && stderr(&o).contains("root"));
}

// --- Requests ---------------------------------------------------------------

#[test]
fn malformed_requests_are_refused() {
    let m = Machine::new();
    for request in [
        &b""[..],
        b"nope",
        b"[]",
        b"{}",
        b"{\"contract\":1}",
        b"\xff\xfe",
        b"{\"contract\":1,\"command\":\"environment.info\",\"args\":[]}",
        b"{\"contract\":1,\"command\":\"environment.info\",\"actor\":\"root\"}",
    ] {
        failure(&m.rpc(request), "invalid_request", 2);
    }
    let unknown = br#"{"contract":1,"command":"environment.info","args":{"path":"/etc"}}"#;
    let error = failure(&m.rpc(unknown), "invalid_request", 2);
    assert_eq!(error["details"]["argument"], "path");
}

#[test]
fn oversized_requests_are_refused() {
    let mut request = br#"{"contract":1,"command":"version"}"#.to_vec();
    request.resize(1 << 20, b' ');
    let error = failure(&Machine::bare().rpc(&request), "invalid_request", 2);
    assert!(error["message"].as_str().unwrap().contains("larger"));
}

#[test]
fn unknown_commands_and_other_contracts_have_their_own_status() {
    let m = Machine::new();
    failure(&m.call("environment.destroy"), "unknown_command", 2);
    failure(&m.call("log.list"), "unknown_command", 2);
    let o = m.rpc(br#"{"contract":2,"command":"environment.info","args":7}"#);
    let error = failure(&o, "incompatible_contract", 3);
    assert_eq!(error["details"], json!({"contract_min":1,"contract_max":1}));
}

// --- environment.info -------------------------------------------------------

#[test]
fn info_describes_a_remote_environment() {
    let m = Machine::new();
    m.write("home/.local/state/spillway/workspaces/a.workspace", "");
    m.write("home/.local/state/spillway/workspaces/b.workspace", "");
    m.write("home/.local/state/spillway/workspaces/b.lock", "");
    let expected = json!({
        "name": "dev-server-1", "kind": "remote", "roles": null, "runner": null,
        "os": "Demo Linux 1", "engine": "podman", "version": VERSION,
        "domain": "dev.example.com", "url_scheme": "https",
        "limits": {"max_workspaces": 4, "ceiling": 4, "max_runs": null,
                   "runs_ceiling": null, "editable": false},
        "usage": {"workspaces": 2}, "auto_update": "patch", "update": null,
        "operator_set": true, "warnings": []
    });
    let rpc = m.call("environment.info");
    assert_eq!(data(&rpc), expected);
    assert!(rpc.stderr.is_empty(), "{}", stderr(&rpc));
    assert_eq!(data(&m.run(&["environment", "info", "--json"])), expected);

    let o = m.run(&["environment", "info"]);
    assert_eq!(o.status.code(), Some(0));
    let text = stdout(&o);
    for part in ["dev-server-1", "dev.example.com (https)", "4 (ceiling 4)"] {
        assert!(text.contains(part), "{part}: {text}");
    }
}

#[test]
fn info_describes_a_local_runner() {
    let m = Machine::bare();
    m.write(
        "home/.config/spillway/environment.conf",
        "SPILLWAY_ENV_NAME=laptop\nSPILLWAY_ROLES=dev,runner\nSPILLWAY_MAX_RUNS=2\n",
    );
    let info = data(&m.call("environment.info"));
    assert_eq!(info["kind"], "local");
    assert_eq!(
        (&info["domain"], &info["url_scheme"]),
        (&json!("localhost"), &json!("http"))
    );
    assert_eq!(info["roles"], json!(["dev", "runner"]));
    assert_eq!(
        info["limits"],
        json!({"max_workspaces": 4, "ceiling": null, "max_runs": 2,
               "runs_ceiling": 4, "editable": true})
    );
    assert_eq!(info["operator_set"], false);
}

#[test]
fn old_setting_names_work_with_one_warning_and_the_new_name_wins() {
    let m = Machine::new();
    m.write(
        &format!("root/{SETTINGS_FILE}"),
        "ENV_NAME=old-name\nDEV_DOMAIN=dev.example.com\nMAX_WORKSPACES=2\n\
         SPILLWAY_ENV_NAME=new-name\n",
    );
    let o = m.call("environment.info");
    let info = data(&o);
    assert_eq!(info["name"], "new-name");
    assert_eq!(info["limits"]["max_workspaces"], 2);
    let log = stderr(&o);
    assert_eq!(log.lines().count(), 1, "{log}");
    assert!(log.contains("MAX_WORKSPACES (now SPILLWAY_MAX_WORKSPACES)"));
}

#[test]
fn info_without_settings_is_not_configured() {
    let m = Machine::bare();
    failure(&m.call("environment.info"), "not_configured", 1);
    m.write(
        &format!("root/{SETTINGS_FILE}"),
        "SPILLWAY_ENV_NAME=dev-1\n",
    );
    let error = failure(&m.call("environment.info"), "not_configured", 1);
    assert_eq!(error["details"]["missing"], json!(["SPILLWAY_DEV_DOMAIN"]));
}

#[test]
fn settings_are_never_executed_and_the_callers_environment_does_not_replace_them() {
    let m = Machine::new();
    let marker = m.path("marker");
    m.write(
        &format!("root/{SETTINGS_FILE}"),
        &format!(
            "{SETTINGS}SPILLWAY_ROLES=$(touch {marker})\ntouch {marker}\n",
            marker = marker.display()
        ),
    );
    let mut command = m.command(&["environment", "info", "--json"]);
    command.env("SPILLWAY_ENV_NAME", "forged");
    let o = command.output().unwrap();
    assert_eq!(data(&o)["name"], "dev-server-1");
    assert!(!marker.exists());
    assert!(!stderr(&o).contains("touch"), "{}", stderr(&o));
}

// --- environment.check ------------------------------------------------------

#[test]
fn a_working_environment_passes_every_check_that_applies() {
    let m = Machine::new();
    let o = m.call("environment.check");
    let report = data(&o);
    let ids: Vec<_> = report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        [
            "settings",
            "engine",
            "proxy",
            "identity",
            "isolation",
            "approvals",
            "metrics"
        ]
    );
    assert_eq!(failed(&report), Vec::<&str>::new(), "{report}");
    assert!(!report.to_string().contains("agent@example.com"));

    let o = m.run(&["environment", "check"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(stdout(&o).lines().all(|l| l.starts_with("ok ")));
}

#[test]
fn a_broken_environment_still_answers() {
    let m = Machine::bare();
    let o = m.run(&["environment", "check", "--json"]);
    let report = data(&o);
    assert_eq!(
        failed(&report),
        ["settings", "engine", "proxy", "identity", "metrics"],
        "{report}"
    );
    let o = m.run(&["environment", "check"]);
    assert_eq!(
        o.status.code(),
        Some(0),
        "checks report, they block nothing"
    );
    assert!(stdout(&o).contains("FAILED"));
}

#[test]
fn the_proxy_check_needs_the_service_and_the_edge_network() {
    let m = Machine::new();
    m.engine("other");
    assert_eq!(failed(&data(&m.call("environment.check"))), ["proxy"]);
    m.engine("edge");
    m.program("systemctl", "case \"$*\" in *traefik*) exit 3 ;; esac");
    assert_eq!(failed(&data(&m.call("environment.check"))), ["proxy"]);
}

#[test]
fn the_approvals_check_needs_a_folder_that_only_the_operator_writes() {
    let m = Machine::new();
    let folder = m.path("root/var/lib/spillway/operator");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o777)).unwrap();
    // Neither can the list of trusted repositories be told: an agent could have removed it.
    let report = data(&m.call("environment.check"));
    assert_eq!(failed(&report), ["isolation", "approvals"]);
    fs::remove_dir(&folder).unwrap();
    assert_eq!(failed(&data(&m.call("environment.check"))), ["approvals"]);
}

#[test]
fn checks_follow_the_roles_and_the_attached_runner() {
    let m = Machine::new();
    let settings = |more: &str| {
        m.write(
            &format!("root/{SETTINGS_FILE}"),
            &format!("{SETTINGS}{more}"),
        )
    };

    settings("SPILLWAY_ROLES=runner\nSPILLWAY_RUNNER=runner-1\n");
    let report = data(&m.call("environment.check"));
    for absent in ["proxy", "runner", "isolation"] {
        assert!(check(&report, absent).is_none(), "{absent}");
    }

    settings("SPILLWAY_ROLES=dev\nSPILLWAY_RUNNER=runner-1\n");
    let report = data(&m.call("environment.check"));
    assert_eq!(check(&report, "runner").unwrap()["ok"], false);
    for (body, ok) in [("[ \"$1\" = status ]", true), ("exit 69", false)] {
        m.program("runq-remote", body);
        let report = data(&m.call("environment.check"));
        assert_eq!(check(&report, "runner").unwrap()["ok"], ok, "{body}");
    }
}

#[test]
fn mixed_isolation_modes_are_a_warning() {
    let m = Machine::new();
    m.write(
        "home/spillway/one/repo/.spillway/project.toml",
        "[agents]\nisolation = \"container\"\n",
    );
    m.write("home/spillway/two/repo/README.md", "");
    let report = data(&m.call("environment.check"));
    assert_eq!(failed(&report), ["isolation"]);
    let info = data(&m.call("environment.info"));
    assert_eq!(info["warnings"][0]["code"], "isolation_mixed");
}

#[test]
fn a_standard_project_fails_the_isolation_check_until_it_is_trusted() {
    let m = Machine::new();
    fs::create_dir_all(m.path("home/spillway/demo/repo/.git")).unwrap();
    m.program(
        "git",
        "case \"$*\" in *useConfigOnly*) echo true ;;\n\
         *remote.origin.url*) echo git@github-acme-demo:acme/demo.git ;;\n\
         *) echo agent@example.com ;; esac",
    );
    let with = |line: &str| {
        let text = format!("{SETTINGS}{line}\n");
        m.write(&format!("root/{SETTINGS_FILE}"), &text);
        data(&m.call("environment.check"))
    };
    let isolation = |report: &Value| check(report, "isolation").unwrap()["message"].to_string();

    let report = with("");
    assert_eq!(failed(&report), ["isolation"]);
    let message = isolation(&report);
    assert!(message.contains("trust add"), "{message}");
    assert!(message.contains("github.com/acme/demo"), "{message}");

    let report = with("SPILLWAY_TRUSTED_REPOS=github.com/acme/demo,github.com/acme/later");
    assert_eq!(failed(&report), Vec::<String>::new());
    // Told, without a failure: it may be about to be cloned.
    let message = isolation(&report);
    assert!(message.contains("not on this environment: github.com/acme/later"));

    // A misspelt setting has no effect, and is named.
    let report = with("SPILLWAY_TRUSTED_REPO=github.com/acme/demo");
    assert_eq!(failed(&report), ["settings", "isolation"]);
    let message = check(&report, "settings").unwrap()["message"].to_string();
    assert!(message.contains("SPILLWAY_TRUSTED_REPO"), "{message}");
}

#[test]
fn an_environment_of_isolated_projects_passes_the_isolation_check() {
    let m = Machine::new();
    m.write(
        "home/spillway/one/repo/.spillway/project.toml",
        "[agents]\nisolation = \"container\"\n",
    );
    let report = data(&m.call("environment.check"));
    assert_eq!(check(&report, "isolation").unwrap()["ok"], true);
    // Nothing is mixed: the environment itself has nothing to warn about.
    let info = data(&m.call("environment.info"));
    assert_eq!(info["warnings"], serde_json::json!([]), "{info}");
}

/// A service manager that applies the limits it is asked, or says so, then runs the program.
const SCOPES: &str = "case \"$*\" in --version) echo 'systemd 257 (257.9-1)'; exit ;; \
     *memory.max*) printf '67108864\\n0\\n%s\\n50000 100000\\n' \"${PIDS:-50}\"; exit ;; esac\n\
     while [ \"$1\" != -- ]; do shift; done; shift; exec \"$@\"";

#[test]
fn a_sandbox_that_does_not_work_fails_the_isolation_check() {
    let m = Machine::new();
    m.write(
        "home/spillway/one/repo/.spillway/project.toml",
        "[agents]\nisolation = \"sandbox\"\n",
    );
    let isolation = || {
        let report = data(&m.call("environment.check"));
        let found = check(&report, "isolation").unwrap();
        let message = found["message"].as_str().unwrap().to_string();
        (found["ok"] == true, message)
    };
    let refused = |why: &str| {
        let (ok, message) = isolation();
        assert!(!ok && message.contains(why), "{why}: {message}");
    };
    refused("bwrap is not installed");
    m.program("bwrap", "echo bubblewrap 0.6.1");
    refused("bwrap is older than 0.8");
    let bwrap = "[ \"$1\" != --version ] || { echo bubblewrap 0.9.0; exit; }";
    m.program("bwrap", bwrap);
    refused("systemd-run is not installed");
    m.program("systemd-run", &SCOPES.replace(":-50", ":-max"));
    refused("does not apply these limits: processes");
    m.program("systemd-run", SCOPES);
    let restricted = "echo 'bwrap: setting up uid map: Permission denied' >&2; exit 1";
    m.program("bwrap", &format!("{bwrap}\n{restricted}"));
    refused("AppArmor");

    // The trial is a whole sandbox, with its filter as its standard input.
    let filtered = "[ $(head -c 200 | wc -c) -gt 64 ] || exit 1\n\
                    case \"$*\" in *--unshare-net*--seccomp*'-- /bin/sh -c :') ;; *) exit 1 ;; esac";
    m.program("bwrap", &format!("{bwrap}\n{filtered}"));
    let (ok, message) = isolation();
    assert!(ok, "{message}");
    assert!(message.contains("(1 sandbox)"), "{message}");

    m.write("root/etc/spillway/sandbox.toml", "folders = [\"/etc\"]\n");
    refused("holds more than programs");
}

#[test]
#[ignore = "needs bubblewrap: set SPILLWAY_E2E_SANDBOX=1"]
fn a_real_sandbox_starts() {
    let m = Machine::new();
    m.write(
        "home/spillway/one/repo/.spillway/project.toml",
        "[agents]\nisolation = \"sandbox\"\n",
    );
    m.program("bwrap", "exec /usr/bin/bwrap \"$@\"");
    match std::env::var("SPILLWAY_E2E_NO_LIMITS").is_ok() {
        true => m.program("systemd-run", SCOPES),
        false => m.program("systemd-run", "exec /usr/bin/systemd-run \"$@\""),
    }
    let mut command = m.command(&["rpc"]);
    for name in ["XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    let request = br#"{"contract":1,"command":"environment.check"}"#;
    let report = data(&feed(command, request));
    let isolation = check(&report, "isolation").unwrap();
    assert_eq!(isolation["ok"], true, "{isolation}");
}

// --- environment.stats ------------------------------------------------------

#[test]
fn stats_are_one_sample_of_proc() {
    let m = Machine::new();
    let o = m.call("environment.stats");
    let sample = data(&o);
    assert_eq!(sample["cpus"], 2);
    assert_eq!(sample["cpu_percent"], 0.0);
    assert_eq!(sample["mem_total_bytes"], 4000 * 1024);
    assert_eq!(sample["mem_used_bytes"], 1000 * 1024);
    let at = sample["sampled_at"].as_str().unwrap();
    assert!(at.ends_with('Z') && at.len() == 20, "{at}");

    let o = m.run(&["environment", "stats"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(stdout(&o).contains("of 2 CPUs"));
}

#[test]
fn stats_without_proc_fail_cleanly() {
    let m = Machine::bare();
    failure(&m.call("environment.stats"), "internal", 1);
}

// --- journal export ----------------------------------------------------------

const JOURNAL: &str = "home/.local/state/spillway/attempts.jsonl";

fn journal_lines() -> String {
    let start = |id: &str, at: &str| {
        json!({"v":1,"event":"start","id":id,"at":at,"task":"T1","repo":"acme/demo",
               "type":"code","level":2,"model":"acme/m@1","agent":"dev-back",
               "language":"rust","lane":"agent","picked_by":"matrix"})
    };
    let review = |id: &str, at: &str| {
        json!({"v":1,"event":"review","id":id,"at":at,"verdict":"accepted",
               "reviewer":"operator"})
    };
    [
        start("old", "2026-12-01T10:00:00Z").to_string(),
        start("new", "2026-12-20T10:00:00Z").to_string(),
        "secret-garbage".to_string(),
        // A recent review of an old attempt goes with its attempt, not alone.
        review("old", "2026-12-21T10:00:00Z").to_string(),
        review("new", "2026-12-21T10:00:00Z").to_string(),
        // Its attempt is on another machine.
        review("elsewhere", "2026-12-21T10:00:00Z").to_string(),
    ]
    .join("\n")
}

fn ids(events: &Value) -> Vec<&str> {
    events
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect()
}

#[test]
fn journal_export_returns_the_events_and_counts_the_unreadable_lines() {
    let m = Machine::bare();
    m.write(JOURNAL, &journal_lines());
    let all = data(&m.call("journal.export"));
    assert_eq!(
        ids(&all["events"]),
        ["old", "new", "old", "new", "elsewhere"]
    );
    assert_eq!(all["skipped"], 1);
    assert_eq!(all["events"][0]["v"], 1);

    let request = br#"{"contract":1,"command":"journal.export","args":{"since":"2026-12-10"}}"#;
    let recent = data(&m.rpc(request));
    assert_eq!(ids(&recent["events"]), ["new", "new", "elsewhere"]);
    assert_eq!(recent["skipped"], 1);
    let cli = m.run(&["journal", "export", "--since", "2026-12-10", "--json"]);
    assert_eq!(data(&cli), recent);
    let text = m.run(&["journal", "export"]);
    assert_eq!(stdout(&text).lines().count(), 5);
    assert!(!stdout(&text).contains("secret") && !stderr(&text).contains("secret"));
    // Read-only.
    assert_eq!(
        fs::read_to_string(m.path(JOURNAL)).unwrap(),
        journal_lines()
    );
}

#[test]
fn journal_export_without_a_journal_is_empty_and_creates_nothing() {
    let m = Machine::bare();
    assert_eq!(
        data(&m.call("journal.export")),
        json!({"events": [], "skipped": 0})
    );
    assert!(!m.path("home/.local").exists());
}

#[test]
fn journal_export_fails_rather_than_answering_empty() {
    let m = Machine::bare();
    fs::create_dir_all(m.path(JOURNAL)).unwrap();
    failure(&m.call("journal.export"), "runtime_error", 1);
    for args in [
        r#"{"since":"yesterday"}"#,
        r#"{"since":1}"#,
        r#"{"file":"/x"}"#,
    ] {
        let request = format!(r#"{{"contract":1,"command":"journal.export","args":{args}}}"#);
        failure(&m.rpc(request.as_bytes()), "invalid_request", 2);
    }
    for args in [&["--since"][..], &["--file", "x"], &["extra"]] {
        let o = m.run(&[&["journal", "export"][..], args].concat());
        assert_eq!(o.status.code(), Some(2), "{args:?}");
    }
}

/// A runner with one run in each part of its queue. Process 42 owns both tickets.
fn runner() -> Machine {
    let m = Machine::new();
    m.write(
        &format!("root/{SETTINGS_FILE}"),
        &format!("{SETTINGS}SPILLWAY_ROLES=runner\n"),
    );
    m.write(
        "root/proc/42/stat",
        "42 (a) b) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 777 20 21\n",
    );
    let ticket = |id: &str, start: u32, rest: &str| {
        format!("job={id}\nproject=demo\npid=42\nstart={start}\nenq=1798200000\nclient=192.0.2.1\nlabel=unit\ncmd=x\n{rest}\n")
    };
    let sha = "a".repeat(40);
    for (number, text) in [
        (
            1,
            ticket(
                "running-1",
                777,
                &format!("state=running\nrun_since=1798200060\nsha={sha}"),
            ),
        ),
        (2, ticket("waiting-1", 777, "state=waiting")),
        // Its owner is gone: the process has another start time.
        (3, ticket("gone-1", 5, "state=waiting")),
        // Ended between the two reads: the history wins.
        (4, ticket("failed-1", 777, "state=running")),
    ] {
        m.write(&format!("home/runq/queue/tickets/{number:012}"), &text);
    }
    m.write(
        "home/runq/history.tsv",
        &format!(
            "2026-12-25 10:00:00\tdone-1\tother\t\tlocal\t0\t5\t0\tdone\nbroken line\n\
             2026-12-25 11:00:00\tfailed-1\tdemo\tlint\t192.0.2.1\t10\t20\t3\tdone\t{sha}\n"
        ),
    );
    m.write(
        "home/runq/logs/failed-1.log",
        "one\n\u{1b}[31mtwo\n<b>three</b>\n",
    );
    m
}

/// Without the time zone of the machine that runs the tests.
fn in_utc(m: &Machine, args: &[&str]) -> Output {
    m.command(args).env("TZ", "UTC").output().unwrap()
}

#[test]
fn run_list_joins_the_queue_and_the_history() {
    let m = runner();
    let list = data(&in_utc(&m, &["run", "list", "--json"]));
    let runs = list["runs"].as_array().unwrap();
    let seen: Vec<_> = runs
        .iter()
        .map(|r| (r["id"].as_str().unwrap(), r["state"].as_str().unwrap()))
        .collect();
    assert_eq!(
        seen,
        [
            ("waiting-1", "waiting"),
            ("running-1", "running"),
            ("failed-1", "failed"),
            ("done-1", "done"),
        ]
    );
    assert_eq!(
        runs[2],
        json!({
            "id": "failed-1", "project": "demo", "commit": "a".repeat(40), "task": "lint",
            "state": "failed", "exit_code": 3, "started_at": "2026-12-25T11:00:10Z",
            "finished_at": "2026-12-25T11:00:30Z", "source": "192.0.2.1",
        })
    );
    assert_eq!(runs[0]["started_at"], Value::Null);
    assert_eq!(runs[1]["exit_code"], Value::Null);
    assert_eq!(runs[3]["commit"], Value::Null);

    let some = &["run", "list", "--project", "demo", "--limit", "1", "--json"];
    let some = data(&in_utc(&m, some));
    assert_eq!(some["runs"].as_array().unwrap().len(), 1);
    let text = in_utc(&m, &["run", "list", "--project", "other"]);
    let text = String::from_utf8(text.stdout).unwrap();
    assert_eq!(
        text,
        "done-1  done  0  other  2026-12-25T10:00:00Z  2026-12-25T10:00:05Z  -\n"
    );
}

#[test]
fn run_output_gives_the_end_of_the_log_as_plain_text() {
    let m = runner();
    let output = |args: &str| {
        let request = format!(r#"{{"contract":1,"command":"run.output","args":{args}}}"#);
        m.rpc(request.as_bytes())
    };
    assert_eq!(
        data(&output(r#"{"id":"failed-1","tail":2}"#)),
        json!({"lines": ["\u{1b}[31mtwo", "<b>three</b>"], "truncated": true, "expired": false})
    );
    let nothing = |expired: bool| json!({"lines": [], "truncated": false, "expired": expired});
    assert_eq!(data(&output(r#"{"id":"done-1"}"#)), nothing(true));
    assert_eq!(data(&output(r#"{"id":"waiting-1"}"#)), nothing(false));

    let text = m.run(&["run", "output", "failed-1"]);
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(!text.contains('\u{1b}'), "{text:?}");

    let error = failure(&output(r#"{"id":"nobody"}"#), "unknown_run", 1);
    assert_eq!(error["details"]["id"], "nobody");
    for args in [
        r#"{}"#,
        r#"{"id":"../history"}"#,
        r#"{"id":1}"#,
        r#"{"id":"failed-1","tail":5001}"#,
        r#"{"id":"failed-1","other":1}"#,
    ] {
        failure(&output(args), "invalid_request", 2);
    }
}

#[test]
fn a_log_that_is_a_link_is_not_followed() {
    let m = runner();
    m.write("home/secret", "secret\n");
    let link = m.path("home/runq/logs/done-1.log");
    std::os::unix::fs::symlink(m.path("home/secret"), link).unwrap();
    let output = m.run(&["run", "output", "done-1", "--json"]);
    failure(&output, "runtime_error", 1);
}

#[test]
fn a_runner_reads_its_queue_where_the_settings_say_and_never_takes_it_for_empty() {
    let m = Machine::new();
    let queue = "root/var/lib/spillway/runq";
    m.write(
        &format!("root/{SETTINGS_FILE}"),
        &format!(
            "{SETTINGS}SPILLWAY_ROLES=runner\nSPILLWAY_RUNNER_USER=spillway-runner\n\
             SPILLWAY_RUNQ_HOME=/var/lib/spillway/runq\n"
        ),
    );
    let check = || {
        let report = data(&m.run(&["environment", "check", "--json"]));
        let checks = report["checks"].as_array().unwrap().clone();
        let entry = checks.into_iter().find(|c| c["id"] == "queue");
        entry.expect("a runner has a queue")
    };
    // Not in the home folder of the agents any more.
    m.write("home/runq/queue/tickets/.keep", "");
    for args in [
        &["run", "list", "--json"][..],
        &["run", "output", "x", "--json"],
    ] {
        let error = failure(&m.run(args), "not_configured", 1);
        assert!(error["message"].as_str().unwrap().contains("bootstrap.sh"));
    }
    assert_eq!(check()["ok"], false);

    fs::create_dir_all(m.path(&format!("{queue}/queue/tickets"))).unwrap();
    let none = data(&m.run(&["run", "list", "--json"]));
    assert_eq!(none, json!({"runs": []}));
    assert_eq!(check()["ok"], true);

    m.write(
        &format!("{queue}/history.tsv"),
        "2026-12-25 10:00:00\tj1\tdemo\t\tdev-1\t0\t5\t0\tdone\n",
    );
    m.write(&format!("{queue}/logs/j1.log"), "hello\n");
    let runs = data(&m.run(&["run", "list", "--json"]));
    assert_eq!(runs["runs"][0]["source"], "dev-1");
    let output = data(&m.run(&["run", "output", "j1", "--json"]));
    assert_eq!(output["lines"], json!(["hello"]));

    // Closed to this account: root would read it anyway.
    if !rustix::process::geteuid().is_root() {
        use std::os::unix::fs::PermissionsExt;
        let tickets = m.path(&format!("{queue}/queue/tickets"));
        fs::set_permissions(&tickets, fs::Permissions::from_mode(0o000)).unwrap();
        failure(&m.run(&["run", "list", "--json"]), "runtime_error", 1);
        assert_eq!(check()["ok"], false);
        fs::set_permissions(&tickets, fs::Permissions::from_mode(0o700)).unwrap();
    }
}

#[test]
fn runs_need_the_runner_role_and_may_be_none() {
    let m = Machine::new();
    let none = data(&m.run(&["run", "list", "--json"]));
    assert_eq!(none, json!({"runs": []}));
    m.write(
        &format!("root/{SETTINGS_FILE}"),
        &format!("{SETTINGS}SPILLWAY_ROLES=dev\n"),
    );
    failure(&m.run(&["run", "list", "--json"]), "invalid_request", 2);
}

#[test]
fn the_gateway_starts_with_a_right_list_only() {
    let dir = TempDir::new().unwrap();
    let list = dir.path().join("egress.toml");
    let gateway = |port: u16| {
        let mut command = Command::new(BIN);
        command
            .env_clear()
            .env("SPILLWAY_TEST_GATEWAY_PORT", port.to_string())
            .arg("egress")
            .arg(&list);
        command
    };
    let missing = gateway(0).output().unwrap();
    assert_eq!(missing.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("cannot read the list"));
    fs::write(&list, "domains = [\"secret-looking value\"]").unwrap();
    let wrong = gateway(0).output().unwrap();
    assert_eq!(wrong.status.code(), Some(1));
    let message = String::from_utf8_lossy(&wrong.stderr).into_owned();
    assert!(message.contains("domain 1 is not a name"), "{message}");
    assert!(!message.contains("secret-looking"), "{message}");

    fs::write(&list, "domains = [\"api.example.com\"]").unwrap();
    let port = {
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        free.local_addr().unwrap().port()
    };
    let mut running = gateway(port).stdout(Stdio::piped()).spawn().unwrap();
    let mut lines = BufReader::new(running.stdout.take().unwrap()).lines();
    assert_eq!(lines.next().unwrap().unwrap(), "gateway: ready");
    let mut client = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    client
        .write_all(b"CONNECT example.net:443 HTTP/1.1\r\n\r\n")
        .unwrap();
    let mut answer = String::new();
    client.read_to_string(&mut answer).unwrap();
    let refusal = lines.next().unwrap().unwrap();
    running.kill().unwrap();
    running.wait().unwrap();
    assert!(answer.starts_with("HTTP/1.1 403 "), "{answer}");
    assert!(
        refusal.starts_with("gateway: refused: example.net"),
        "{refusal}"
    );
}

/// The parent is a shell that asks the kernel for nothing, as when a security profile made it forget.
#[cfg(target_os = "linux")]
#[test]
fn the_gateway_of_a_sandbox_ends_with_its_parent() {
    let dir = TempDir::new().unwrap();
    let list = dir.path().join("egress.toml");
    fs::write(&list, "domains = [\"api.example.com\"]").unwrap();
    let start = |script: &str| {
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", script, BIN])
            .args([&list, &dir.path().join("socket")])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command.spawn().unwrap()
    };

    let mut parent = start("\"$0\" egress \"$1\" \"$2\" & echo $!; wait");
    let mut lines = BufReader::new(parent.stdout.take().unwrap()).lines();
    let gateway = lines.next().unwrap().unwrap();
    assert_eq!(lines.next().unwrap().unwrap(), "gateway: ready");
    parent.kill().unwrap();
    parent.wait().unwrap();
    // Its output is still read here: only the end of its parent can end it.
    let over = || match fs::read_to_string(format!("/proc/{gateway}/stat")) {
        Ok(stat) => stat.contains(") Z "),
        Err(_) => true,
    };
    let ended = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(50));
        over()
    });
    assert!(ended, "the gateway outlives its parent");

    // Nobody is left when it starts: it does not.
    fs::remove_file(dir.path().join("socket")).unwrap();
    let mut late = start("read go; exec \"$0\" egress \"$1\" \"$2\"");
    drop(late.stdout.take());
    late.stdin.take().unwrap().write_all(b"go\n").unwrap();
    let late = late.wait_with_output().unwrap();
    assert_eq!(late.status.code(), Some(1));
    let message = String::from_utf8_lossy(&late.stderr).into_owned();
    assert!(message.contains("nobody waits"), "{message}");
}
