//! The requests to the root service and `self-update`, through the built binary, on a throwaway
//! remote environment: a temporary `/`, the home of a fake agent account, and a fake release
//! server behind a fake `curl`. Nothing is run as root and nothing real is installed.
#![cfg(all(unix, target_os = "linux", target_arch = "x86_64", debug_assertions))]

#[path = "../../spillway-common/tests/support/executable.rs"]
mod executable;

use executable::write_executable;
use std::fs;
use std::io::{Cursor, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use minisign::KeyPair;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use spillway_common::release::LICENCES;
use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_spillway-env");
const NEXT: &str = "999.0.0";
const SETTINGS_FILE: &str = "root/etc/spillway/environment.conf";
const SETTINGS: &str = "SPILLWAY_ENV_NAME=dev-server-1\nSPILLWAY_DEV_DOMAIN=dev.example.com\n\
                        SPILLWAY_OPERATOR=Jane Doe\nSPILLWAY_ROLES=dev\n";
const INSTALLED: [&str; 3] = ["spillway-env", "spillway-log", "spillway-project"];

struct Machine {
    dir: TempDir,
    key: KeyPair,
}

impl Machine {
    fn new() -> Self {
        let m = Self {
            dir: tempfile::tempdir().unwrap(),
            key: KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap(),
        };
        for folder in ["root/proc", "home", "programs", "server"] {
            fs::create_dir_all(m.path(folder)).unwrap();
        }
        m.write(SETTINGS_FILE, SETTINGS);
        m.write("root/etc/spillway/layout-version", "6\n");
        let owner = fs::metadata(m.path("home")).unwrap();
        m.write(
            "root/etc/passwd",
            &format!(
                "root:x:0:0::/root:/bin/sh\nspillway-agent:x:{}:{}::{}:/bin/sh\n",
                owner.uid(),
                owner.gid(),
                m.path("home").display()
            ),
        );
        for folder in ["requests", "status"] {
            fs::create_dir_all(m.path("root/var/lib/spillway").join(folder)).unwrap();
        }
        for name in INSTALLED {
            m.executable(&format!("root/usr/local/bin/{name}"), "echo old");
        }
        m.write(
            "root/etc/spillway/release.pub",
            &m.key.pk.clone().to_box().unwrap().into_string(),
        );
        m.program(
            "systemctl",
            &format!("echo \"$*\" >> '{}'", m.path("log").display()),
        );
        let server = m.path("server").display().to_string();
        let log = m.path("log").display().to_string();
        m.program(
            "curl",
            &format!(
                "while [ $# -gt 0 ]; do case \"$1\" in\n\
                 --output) out=$2; shift ;;\n--url) url=$2; shift ;;\nesac; shift; done\n\
                 echo \"get $url\" >> '{log}'\n\
                 case \"$url\" in\n\
                 *per_page=100) file='{server}/list.json' ;;\n\
                 *) file='{server}/'${{url#*/download/}} ;;\nesac\n\
                 [ -f \"$file\" ] || {{ echo 404 >&2; exit 22; }}\n\
                 cat \"$file\" > \"$out\""
            ),
        );
        m
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
    }

    fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.path(relative)).unwrap_or_default()
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.path(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn executable(&self, relative: &str, body: &str) {
        write_executable(&self.path(relative), &format!("#!/bin/sh\n{body}\n"));
    }

    fn program(&self, name: &str, body: &str) {
        self.executable(&format!("programs/{name}"), body);
    }

    /// A signed release on the fake server.
    fn publish(&self, version: &str, signed_as: &str) {
        let folder = format!("server/v{version}");
        let mut sums = String::new();
        for name in INSTALLED.into_iter().chain(["spillway-orchestrator"]) {
            let body = if name == "spillway-env" {
                format!("echo '{{\"name\":\"{name}\",\"version\":\"{version}\"}}'")
            } else {
                format!("echo {name} {version}")
            };
            self.executable(&format!("{folder}/{name}"), &body);
            let bytes = fs::read(self.path(&format!("{folder}/{name}"))).unwrap();
            let sum: String = Sha256::digest(&bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            sums += &format!("{sum}  {name}\n");
        }
        let text = format!("licences of {version}");
        let sum: String = Sha256::digest(&text)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        sums += &format!("{sum}  {LICENCES}\n");
        self.write(&format!("{folder}/{LICENCES}"), &text);
        let comment = format!("spillway v{signed_as}");
        let signature =
            minisign::sign(None, &self.key.sk, Cursor::new(&sums), Some(&comment), None).unwrap();
        self.write(&format!("{folder}/checksums.txt"), &sums);
        self.write(
            &format!("{folder}/checksums.txt.minisig"),
            &signature.into_string(),
        );
    }

    fn run_as(&self, uid: &str, args: &[&str], input: Option<&str>) -> Output {
        let mut command = Command::new(BIN);
        command
            .args(args)
            .env_clear()
            .env("HOME", self.path("home"))
            .env("SPILLWAY_TEST_ROOT", self.path("root"))
            .env("SPILLWAY_TEST_PROGRAMS", self.path("programs"))
            .env("SPILLWAY_TEST_UID", uid)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin
            .write_all(input.unwrap_or_default().as_bytes())
            .unwrap();
        drop(stdin);
        child.wait_with_output().unwrap()
    }

    /// A request of the agent account: the last line of the answer.
    fn request(&self, command: &str, args: Value) -> Value {
        let request = json!({"contract":1,"command":command,"args":args}).to_string();
        last_line(&self.run_as("1000", &["rpc"], Some(&request)))
    }

    /// One run of the service.
    fn service(&self) -> Value {
        let o = self.run_as("0", &["self-update", "--json"], None);
        let answer = last_line(&o);
        assert_eq!(answer["ok"], true, "{answer}");
        answer["data"]["handled"].clone()
    }

    fn info(&self) -> Value {
        self.program("engine", "exit 1");
        self.request("environment.info", json!({}))["data"].clone()
    }

    fn installed(&self, name: &str) -> String {
        self.read(&format!("root/usr/local/bin/{name}"))
    }

    fn untouched(&self) {
        for name in INSTALLED {
            assert!(self.installed(name).contains("echo old"), "{name}");
        }
    }

    fn pending(&self, kind: &str) -> bool {
        self.path(&format!("root/var/lib/spillway/requests/{kind}.json"))
            .exists()
    }
}

fn last_line(o: &Output) -> Value {
    let stdout = String::from_utf8_lossy(&o.stdout);
    let line = stdout.lines().last().unwrap_or_else(|| {
        panic!("no answer: {}", String::from_utf8_lossy(&o.stderr));
    });
    serde_json::from_str(line).unwrap()
}

#[test]
fn requests_are_dropped_and_every_refusal_says_why() {
    let m = Machine::new();
    let ok = m.request("environment.request-update", json!({"version": NEXT}));
    assert_eq!(
        ok["data"]["request"],
        json!({"kind":"update","value":NEXT,"state":"pending"})
    );
    assert_eq!(
        m.info()["update"],
        json!({"version":NEXT,"state":"pending","message":null})
    );
    let limit = m.request("environment.request-limit", json!({"max_workspaces": 2}));
    assert_eq!(limit["data"]["limits"]["max_workspaces"], 4, "{limit}");
    // Nothing has changed yet: only the service changes settings.
    assert_eq!(m.read(SETTINGS_FILE), SETTINGS);

    m.write("home/.local/state/spillway/workspaces/a.workspace", "");
    for (command, args, code) in [
        ("update", json!({"version":"0.0.1"}), "update_refused"),
        ("update", json!({"version":"$(id)"}), "invalid_request"),
        ("update", json!({}), "invalid_request"),
        ("limit", json!({"max_workspaces": 5}), "limit_above_ceiling"),
        ("limit", json!({"max_workspaces": 0}), "invalid_request"),
        ("limit", json!({"max_runs": 2}), "invalid_request"),
        ("roles", json!({"roles":["runner"]}), "invalid_request"),
        ("roles", json!({"roles":[]}), "invalid_request"),
        ("roles", json!({"roles":["sensei"]}), "invalid_request"),
        ("runner", json!({"runner":"run-9"}), "update_refused"),
        (
            "runner",
            json!({"runner":"dev-server-1"}),
            "invalid_request",
        ),
        ("runner", json!({}), "invalid_request"),
    ] {
        let answer = m.request(&format!("environment.request-{command}"), args.clone());
        assert_eq!(answer["error"]["code"], code, "{command} {args}: {answer}");
        assert!(!answer["error"]["message"].as_str().unwrap().is_empty());
    }
    assert!(!m.pending("roles") && !m.pending("runner"));

    for args in [
        &["environment", "request-roles", "dev,orchestrator"][..],
        &["environment", "request-runner", "--none"],
        &["environment", "request-limit", "--max-workspaces", "3"],
    ] {
        let o = m.run_as("1000", args, None);
        assert_eq!(o.status.code(), Some(0), "{args:?}");
    }
    assert!(m.pending("roles") && m.pending("runner"));
}

#[test]
fn without_the_service_a_request_is_not_accepted() {
    let m = Machine::new();
    fs::remove_dir(m.path("root/var/lib/spillway/requests")).unwrap();
    let answer = m.request("environment.request-update", json!({"version": NEXT}));
    assert_eq!(answer["error"]["code"], "not_configured", "{answer}");
}

#[test]
fn the_service_is_for_root_only() {
    let m = Machine::new();
    let o = m.run_as("1000", &["self-update", "--json"], None);
    assert_eq!(last_line(&o)["error"]["code"], "not_permitted");
}

#[test]
fn the_service_applies_settings_after_checking_them_again() {
    let m = Machine::new();
    m.publish(env!("CARGO_PKG_VERSION"), env!("CARGO_PKG_VERSION"));
    m.request("environment.request-limit", json!({"max_workspaces": 2}));
    m.request(
        "environment.request-roles",
        json!({"roles":["dev","orchestrator"]}),
    );
    m.write(
        SETTINGS_FILE,
        &format!("{SETTINGS}SPILLWAY_RUNNER=run-1\nSPILLWAY_AUTO_UPDATE=off\n"),
    );
    m.request("environment.request-runner", json!({"runner": null}));
    let handled = m.service();
    assert_eq!(handled.as_array().unwrap().len(), 3, "{handled}");
    let settings = m.read(SETTINGS_FILE);
    assert!(
        settings.contains("SPILLWAY_MAX_WORKSPACES=2\n"),
        "{settings}"
    );
    assert!(settings.contains("SPILLWAY_ROLES=dev,orchestrator\n"));
    assert!(!settings.contains("SPILLWAY_RUNNER="), "{settings}");
    assert!(m
        .installed("spillway-orchestrator")
        .contains("spillway-orchestrator"));
    assert!(!m.pending("roles"));

    m.request("environment.request-roles", json!({"roles":["dev"]}));
    m.service();
    assert!(!m.path("root/usr/local/bin/spillway-orchestrator").exists());
    assert_eq!(m.service(), json!([]));
}

#[test]
fn a_forged_request_changes_nothing() {
    let m = Machine::new();
    m.write(
        SETTINGS_FILE,
        &format!("{SETTINGS}SPILLWAY_AUTO_UPDATE=off\n"),
    );
    let before = m.read(SETTINGS_FILE);
    let folder = "root/var/lib/spillway/requests";
    m.write(
        &format!("{folder}/max_workspaces.json"),
        r#"{"format":1,"value":99}"#,
    );
    m.write(
        &format!("{folder}/runner.json"),
        r#"{"format":1,"value":"x\nSPILLWAY_ROOT=/"}"#,
    );
    // A link to a file of root is not followed.
    m.write("secret", r#"{"format":1,"value":["runner"]}"#);
    std::os::unix::fs::symlink(m.path("secret"), m.path(&format!("{folder}/roles.json"))).unwrap();
    fs::create_dir_all(m.path(&format!("{folder}/update.json"))).unwrap();
    let handled = m.service();
    for entry in handled.as_array().unwrap() {
        assert_eq!(entry["state"], "refused", "{handled}");
    }
    assert_eq!(handled.as_array().unwrap().len(), 4);
    assert_eq!(m.read(SETTINGS_FILE), before);
    assert!(m.path("secret").exists());
    m.untouched();
}

#[test]
fn an_update_waits_for_the_agents_then_switches_every_binary() {
    let m = Machine::new();
    m.publish(NEXT, NEXT);
    m.write("root/proc/42/comm", "claude\n");
    m.write("root/proc/42/environ", "");
    m.request("environment.request-update", json!({"version": NEXT}));
    let handled = m.service();
    assert_eq!(handled[0]["state"], "waiting", "{handled}");
    assert!(m.pending("update"));
    assert_eq!(m.info()["update"]["state"], "waiting");
    m.untouched();

    fs::remove_dir_all(m.path("root/proc/42")).unwrap();
    let handled = m.service();
    assert_eq!(handled[0]["state"], "done", "{handled}");
    for name in INSTALLED {
        assert!(m.installed(name).contains(NEXT), "{name}");
    }
    let licences = m.read(&format!("root/usr/local/share/doc/spillway/{LICENCES}"));
    assert_eq!(licences, format!("licences of {NEXT}"));
    // `install` must know the new files as its own, or it would refuse to replace them later.
    let record: Value =
        serde_json::from_str(&m.read("root/var/lib/spillway/installed.json")).unwrap();
    for name in INSTALLED {
        let sha256: String = Sha256::digest(m.installed(name))
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(record[name], json!({"version": NEXT, "sha256": sha256}));
    }
    // Only what was installed is updated.
    assert!(!m.path("root/usr/local/bin/spillway-orchestrator").exists());
    assert_eq!(m.info()["update"]["state"], "done");
}

#[test]
fn a_wrong_release_is_never_installed() {
    type Spoil = fn(&Machine);
    let break_it: [(&str, Spoil); 4] = [
        ("checksum", |m| {
            m.write(&format!("server/v{NEXT}/spillway-log"), "#!/bin/sh\n");
        }),
        // A genuine list of another version, served under this one.
        ("signature is not for", |m| m.publish(NEXT, "1.0.0")),
        ("signature", |m| {
            let sums = m.read(&format!("server/v{NEXT}/checksums.txt"));
            m.write(&format!("server/v{NEXT}/checksums.txt"), &(sums + "\n"));
        }),
        ("release key", |m| {
            fs::remove_file(m.path("root/etc/spillway/release.pub")).unwrap();
        }),
    ];
    for (why, spoil) in break_it {
        let m = Machine::new();
        m.publish(NEXT, NEXT);
        spoil(&m);
        m.request("environment.request-update", json!({"version": NEXT}));
        let handled = m.service();
        assert_eq!(handled[0]["state"], "failed", "{why}: {handled}");
        assert!(
            handled[0]["message"].as_str().unwrap().contains(why),
            "{handled}"
        );
        m.untouched();
    }
}

#[test]
fn the_daily_look_follows_the_mode_of_the_settings() {
    let m = Machine::new();
    let list = json!([
        {"tag_name": "v0.1.9", "draft": false, "prerelease": false},
        {"tag_name": "v0.2.0", "draft": false, "prerelease": false},
    ]);
    m.write("server/list.json", &list.to_string());
    m.publish("0.1.9", "0.1.9");
    // `patch` is the default.
    let handled = m.service();
    assert_eq!(handled[0]["state"], "done", "{handled}");
    assert!(m.installed("spillway-log").contains("0.1.9"));
    let asked = m.read("log").matches("per_page").count();
    assert_eq!(m.service(), json!([]));
    assert_eq!(
        m.read("log").matches("per_page").count(),
        asked,
        "once a day"
    );
}

#[test]
fn setup_as_root_gives_the_operator_account_its_folder() {
    let m = Machine::new();
    let setup = || last_line(&m.run_as("0", &["setup", "--json"], None));
    // Without that account, the environment is set up and nothing can be approved.
    let answer = setup();
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["data"]["approvals"], Value::Null);

    let folder = m.path("root/var/lib/spillway/operator");
    let agents = m.read("root/etc/passwd");
    let owner = fs::metadata(m.path("home")).unwrap();
    // Only root gives a folder away: elsewhere, the account is the one of the tests.
    let uid = match owner.uid() {
        0 => 54322,
        uid => uid,
    };
    let account = format!(
        "spillway-operator:x:{uid}:{}::/home/o:/bin/sh\n",
        owner.gid()
    );
    let others = agents.replace(&format!(":x:{}:", owner.uid()), ":x:54321:");
    m.write("root/etc/passwd", &format!("{others}{account}"));
    if owner.uid() == 0 {
        assert_eq!(setup()["data"]["approvals"], folder.display().to_string());
        let made = fs::metadata(&folder).unwrap();
        assert_eq!((made.uid(), made.mode() & 0o777), (uid, 0o755));
    }

    // The same account for both: an agent could approve.
    m.write(
        "root/etc/passwd",
        &format!(
            "spillway-agent:x:{uid}:{}::/:/bin/sh\n{account}",
            owner.gid()
        ),
    );
    assert_eq!(setup()["error"]["code"], "not_permitted");
}

#[test]
fn setup_as_root_installs_the_service() {
    let m = Machine::new();
    fs::remove_dir_all(m.path("root/var")).unwrap();
    let o = m.run_as("0", &["setup", "--json"], None);
    let answer = last_line(&o);
    assert_eq!(
        answer["data"]["service"], "spillway-env-update.service",
        "{answer}"
    );
    let unit = |name: &str| {
        m.read(&format!(
            "root/etc/systemd/system/spillway-env-update.{name}"
        ))
    };
    assert!(unit("service").contains(
        "ExecStart=/usr/local/bin/spillway-env self-update --agent-user spillway-agent\n"
    ));
    assert!(unit("path").contains("PathChanged=/var/lib/spillway/requests\n"));
    assert!(unit("timer").contains("OnUnitInactiveSec=5min\n"));
    assert!(m.read("log").contains("enable --now"));
    let requests = fs::metadata(m.path("root/var/lib/spillway/requests")).unwrap();
    assert_eq!(requests.permissions().mode() & 0o777, 0o700);

    m.write(
        "root/etc/systemd/system/spillway-env-update.timer",
        "mine\n",
    );
    let o = m.run_as("0", &["setup", "--json"], None);
    assert_eq!(last_line(&o)["error"]["code"], "runtime_error");
    assert_eq!(unit("timer"), "mine\n");
}

#[test]
fn another_account_cannot_hold_the_locks_of_the_service() {
    let m = Machine::new();
    m.publish(NEXT, NEXT);
    // Who can open a file can lock it, for ever: left open by an earlier version.
    let locks = ["self-update.lock", "install.lock"].map(|name| {
        let relative = format!("root/var/lib/spillway/{name}");
        m.write(&relative, "");
        let file = m.path(&relative);
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        file
    });
    m.request("environment.request-update", json!({"version": NEXT}));
    assert_eq!(m.service()[0]["state"], "done");
    for lock in locks {
        let mode = fs::metadata(&lock).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{}", lock.display());
    }
}

#[test]
fn a_folder_left_where_requests_are_taken_does_not_stop_the_service() {
    let m = Machine::new();
    let folder = "root/var/lib/spillway/requests";
    m.write(&format!("{folder}/.max_workspaces.claimed/x"), "");
    m.request("environment.request-limit", json!({"max_workspaces": 2}));
    let handled = m.service();
    assert_eq!(handled[0]["state"], "done", "{handled}");
    assert!(m.read(SETTINGS_FILE).contains("SPILLWAY_MAX_WORKSPACES=2"));
}

/// The tree of the agent is deeper than a recursive removal can follow.
#[test]
fn a_deep_tree_in_the_place_of_a_request_does_not_stop_the_service() {
    let m = Machine::new();
    let folder = m.path("root/var/lib/spillway/requests");
    let (chain, outer) = (m.path("chain"), m.path("outer"));
    fs::create_dir(&chain).unwrap();
    // One level at a time, so that no path is ever long.
    for _ in 0..100_000 {
        fs::create_dir(&outer).unwrap();
        fs::rename(&chain, outer.join("d")).unwrap();
        fs::rename(&outer, &chain).unwrap();
    }
    fs::rename(&chain, folder.join("max_runs.json")).unwrap();
    m.request("environment.request-limit", json!({"max_workspaces": 2}));
    let o = m.run_as("0", &["self-update", "--json"], None);
    // Taken apart again before anything can fail: removing the temporary folder would recurse.
    for entry in fs::read_dir(&folder).unwrap() {
        let mut top = entry.unwrap().path();
        while top.join("d").is_dir() {
            fs::rename(top.join("d"), &outer).unwrap();
            fs::remove_dir(&top).unwrap();
            fs::rename(&outer, &chain).unwrap();
            top = chain.clone();
        }
    }
    assert!(o.status.success(), "{:?}", o.status);
    assert!(m.read(SETTINGS_FILE).contains("SPILLWAY_MAX_WORKSPACES=2"));
}

#[test]
fn a_refused_update_request_does_not_put_off_the_daily_look() {
    let m = Machine::new();
    let list = json!([{"tag_name": "v0.1.9", "draft": false, "prerelease": false}]);
    m.write("server/list.json", &list.to_string());
    m.publish("0.1.9", "0.1.9");
    // Older than what is installed: an agent could drop one before every run.
    m.write(
        "root/var/lib/spillway/requests/update.json",
        r#"{"format":1,"value":"0.0.1"}"#,
    );
    let handled = m.service();
    assert_eq!(handled[0]["state"], "refused", "{handled}");
    assert_eq!(handled[1]["state"], "done", "{handled}");
    assert!(m.installed("spillway-log").contains("0.1.9"));
}

const LOCAL_SETTINGS: &str = "home/.config/spillway/environment.conf";

/// The same machine as a local environment: the operator's own files, no root.
struct Local {
    m: Machine,
    uid: String,
}

impl Local {
    fn new() -> Self {
        let m = Machine::new();
        fs::remove_file(m.path(SETTINGS_FILE)).unwrap();
        m.write(
            LOCAL_SETTINGS,
            "# mine\nSPILLWAY_ENV_NAME=local\nSPILLWAY_ROLES=sensei,dev\n",
        );
        let mut record = serde_json::Map::new();
        for name in INSTALLED {
            let file = format!("home/.local/bin/{name}");
            m.executable(&file, "echo old");
            let sha256: String = Sha256::digest(m.read(&file))
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            record.insert(name.into(), json!({"version": "0.0.1", "sha256": sha256}));
        }
        m.write(
            "home/.local/state/spillway/installed.json",
            &Value::Object(record).to_string(),
        );
        let uid = fs::metadata(m.path("home")).unwrap().uid().to_string();
        Self { m, uid }
    }

    fn request(&self, command: &str, args: Value) -> Value {
        let request = json!({"contract":1,"command":command,"args":args}).to_string();
        last_line(&self.m.run_as(&self.uid, &["rpc"], Some(&request)))
    }

    fn update(&self) -> Value {
        self.request("environment.request-update", json!({"version": NEXT}))
    }

    fn installed(&self, name: &str) -> String {
        self.m.read(&format!("home/.local/bin/{name}"))
    }

    fn info(&self) -> Value {
        self.m.program("engine", "exit 1");
        self.request("environment.info", json!({}))["data"].clone()
    }
}

#[test]
fn a_local_environment_updates_at_once_when_nothing_runs() {
    let l = Local::new();
    l.m.publish(NEXT, NEXT);
    l.m.write("root/proc/42/comm", "claude\n");
    l.m.write("root/proc/42/environ", "");
    let answer = l.update();
    assert_eq!(answer["error"]["code"], "busy", "{answer}");
    assert_eq!(l.info()["update"], Value::Null);

    fs::remove_dir_all(l.m.path("root/proc/42")).unwrap();
    let answer = l.update();
    assert_eq!(answer["data"]["request"]["state"], "done", "{answer}");
    for name in INSTALLED {
        assert!(l.installed(name).contains(NEXT), "{name}");
    }
    assert_eq!(l.info()["update"]["state"], "done");
    let share = "home/.local/share/doc/spillway";
    let licences = l.m.read(&format!("{share}/{LICENCES}"));
    assert_eq!(licences, format!("licences of {NEXT}"));
    // `install` still knows the files as its own.
    let record = l.m.read("home/.local/state/spillway/installed.json");
    assert!(
        record.contains(NEXT) && !record.contains("0.0.1"),
        "{record}"
    );
}

#[test]
fn a_local_update_replaces_nothing_it_cannot_verify_or_did_not_write() {
    let untouched = |l: &Local, but: &str| {
        for name in INSTALLED.into_iter().filter(|n| *n != but) {
            assert!(l.installed(name).contains("echo old"), "{name}");
        }
    };

    let l = Local::new();
    l.m.publish(NEXT, "0.0.1");
    let answer = l.update();
    assert_eq!(answer["error"]["code"], "runtime_error", "{answer}");
    untouched(&l, "");
    assert_eq!(l.info()["update"]["state"], "failed");

    l.m.publish(NEXT, NEXT);
    fs::remove_file(l.m.path("root/etc/spillway/release.pub")).unwrap();
    assert_eq!(l.update()["error"]["code"], "not_configured");
    untouched(&l, "");

    let l = Local::new();
    l.m.publish(NEXT, NEXT);
    l.m.executable("home/.local/bin/spillway-log", "echo mine");
    assert_eq!(l.update()["error"]["code"], "not_permitted");
    assert!(l.installed("spillway-log").contains("echo mine"));
    untouched(&l, "spillway-log");

    let old = l.request("environment.request-update", json!({"version": "0.0.1"}));
    assert_eq!(old["error"]["code"], "update_refused", "{old}");
}

#[test]
fn local_roles_are_written_and_the_orchestrator_follows() {
    let l = Local::new();
    let version = env!("CARGO_PKG_VERSION");
    l.m.publish(version, version);
    let file = l.m.path("home/.local/bin/spillway-orchestrator");

    let answer = l.request(
        "environment.request-roles",
        json!({"roles": ["dev", "orchestrator"]}),
    );
    assert_eq!(answer["data"]["request"]["state"], "done", "{answer}");
    assert!(l
        .m
        .read(LOCAL_SETTINGS)
        .contains("SPILLWAY_ROLES=sensei,dev,orchestrator\n"));
    assert!(file.is_file());

    l.request("environment.request-roles", json!({"roles": ["dev"]}));
    assert!(l
        .m
        .read(LOCAL_SETTINGS)
        .contains("SPILLWAY_ROLES=sensei,dev\n"));
    assert!(!file.exists());

    // A file Spillway did not install stays.
    l.m.executable("home/.local/bin/spillway-orchestrator", "echo mine");
    l.request("environment.request-roles", json!({"roles": ["dev"]}));
    assert!(file.is_file());

    l.m.write("home/.local/state/spillway/workspaces/a.workspace", "");
    let refused = l.request("environment.request-roles", json!({"roles": ["runner"]}));
    assert_eq!(refused["error"]["code"], "invalid_request", "{refused}");
    let refused = l.request("environment.request-roles", json!({"roles": ["sensei"]}));
    assert_eq!(refused["error"]["code"], "invalid_request", "{refused}");
    assert!(l
        .m
        .read(LOCAL_SETTINGS)
        .contains("SPILLWAY_ROLES=sensei,dev\n"));
}

#[test]
fn without_the_release_key_the_orchestrator_role_is_not_declared() {
    let l = Local::new();
    fs::remove_file(l.m.path("root/etc/spillway/release.pub")).unwrap();
    let answer = l.request(
        "environment.request-roles",
        json!({"roles": ["dev", "orchestrator"]}),
    );
    assert_eq!(answer["error"]["code"], "not_configured", "{answer}");
    assert!(l
        .m
        .read(LOCAL_SETTINGS)
        .contains("SPILLWAY_ROLES=sensei,dev\n"));
}

#[test]
fn a_local_runner_is_written_and_removed() {
    let l = Local::new();
    let ask = |runner: Value| l.request("environment.request-runner", json!({"runner": runner}));
    // This environment, without the runner role; then one it cannot check.
    assert_eq!(ask(json!("local"))["error"]["code"], "invalid_request");
    assert_eq!(ask(json!("other"))["error"]["code"], "update_refused");

    l.m.write(
        LOCAL_SETTINGS,
        "SPILLWAY_ENV_NAME=local\nSPILLWAY_ROLES=sensei,dev,runner\n",
    );
    assert_eq!(ask(json!("local"))["data"]["request"]["state"], "done");
    assert!(l.m.read(LOCAL_SETTINGS).contains("SPILLWAY_RUNNER=local\n"));
    assert_eq!(ask(Value::Null)["data"]["request"]["state"], "done");
    assert!(!l.m.read(LOCAL_SETTINGS).contains("SPILLWAY_RUNNER"));
}
