//! A local environment (the operator's workstation) through the built binary: `setup`,
//! `environment.request-limit`, and workspaces served at `http://<slug>.localhost:<port>`. A
//! temporary `/` and home folder, real Git, and a fake engine, systemd and probe.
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
const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../spillway-engine/tests/fixtures"
);
const SETTINGS: &str = ".config/spillway/environment.conf";
const UNIT: &str = ".config/containers/systemd/traefik.container";
const CONFIG: &str = ".config/spillway/traefik/traefik.yml";

struct Machine {
    dir: TempDir,
}

impl Machine {
    /// A workstation on which nothing of Spillway is set up.
    fn new() -> Self {
        let m = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        for folder in ["root", "home", "programs"] {
            fs::create_dir(m.path(folder)).unwrap();
        }
        let log = m.path("log").display().to_string();
        let pulled = m.path("pulled").display().to_string();
        m.program(
            "engine",
            &format!(
                "case \"$1 $2\" in\n\
                 \"version \"*) cat '{FIXTURES}/version.json' ;;\n\
                 \"info \"*) cat '{FIXTURES}/info.json' ;;\n\
                 \"network ls\") echo '[]' ;;\n\
                 \"network create\") echo \"$*\" >> '{log}' ;;\n\
                 \"pull \"*) echo \"$*\" >> '{log}'; : > '{pulled}' ;;\n\
                 \"image inspect\") if [ -f '{pulled}' ]; then echo '[{{\"Id\":\"0123abcd\"}}]'\n\
                 else echo 'Error: x: image not known' >&2; exit 125; fi ;;\n\
                 \"ps \"*) echo '[]' ;;\n\
                 *) echo \"unexpected $*\" >&2; exit 1 ;;\nesac"
            ),
        );
        // Active once restarted.
        let started = m.path("started").display().to_string();
        m.program(
            "systemctl",
            &format!(
                "echo \"systemctl $*\" >> '{log}'\n\
                 case \"$2\" in\n\
                 restart) : > '{started}' ;;\n\
                 is-active) [ -f '{started}' ] || exit 3 ;;\nesac"
            ),
        );
        m.program("curl", &format!("echo \"$*\" >> '{log}'; printf 404"));
        m.program("git", "exec /usr/bin/git \"$@\"");
        m
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
    }

    fn home(&self, relative: &str) -> PathBuf {
        self.path("home").join(relative)
    }

    fn read(&self, path: PathBuf) -> String {
        fs::read_to_string(path).unwrap_or_default()
    }

    fn settings(&self) -> String {
        self.read(self.home(SETTINGS))
    }

    fn write(&self, path: PathBuf, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn program(&self, name: &str, body: &str) {
        let path = self.path(&format!("programs/{name}"));
        write_executable(&path, &format!("#!/bin/sh\n{body}\n"));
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
        let request = json!({"contract": 1, "command": command, "args": args});
        let mut child = self
            .command(&["rpc"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(request.to_string().as_bytes()).unwrap();
        drop(stdin);
        child.wait_with_output().unwrap()
    }

    /// A clone of `demo` whose `up` command records what it receives.
    fn project(&self) {
        let repo = self.home("spillway/demo/repo");
        self.write(
            repo.join(".spillway/project.toml"),
            "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"demo\"\n\
             [workspace]\nup = [\".spillway/up\"]\ndown = [\".spillway/up\"]\n",
        );
        let up = repo.join(".spillway/up");
        let record = self.path("received").display().to_string();
        write_executable(&up, &format!("#!/bin/sh\nenv > '{record}'\n"));
        for args in [
            &["init", "--quiet", "--initial-branch=main"][..],
            &["add", "--all"],
            &["commit", "--quiet", "-m", "c"],
        ] {
            let status = Command::new("/usr/bin/git")
                .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
                .args(args)
                .current_dir(&repo)
                .env_clear()
                .env("HOME", self.path("home"))
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?}");
        }
    }
}

fn last(o: &Output) -> Value {
    let text = String::from_utf8_lossy(&o.stdout);
    let line = text.lines().last().expect("a result line");
    serde_json::from_str(line).unwrap_or_else(|_| panic!("not JSON: {text}"))
}

#[track_caller]
fn data(o: &Output) -> Value {
    let result = last(o);
    assert_eq!(
        (o.status.code(), &result["ok"]),
        (Some(0), &json!(true)),
        "{result} {}",
        String::from_utf8_lossy(&o.stderr)
    );
    result["data"].clone()
}

#[track_caller]
fn failure(o: &Output, code: &str) -> Value {
    let result = last(o);
    assert_eq!(result["error"]["code"], code, "{result}");
    assert_ne!(o.status.code(), Some(0));
    result["error"].clone()
}

#[test]
fn setup_writes_the_settings_and_a_loopback_proxy_unit_and_can_run_again() {
    let m = Machine::new();
    let done = data(&m.cli(&["setup", "--operator", "Jane Doe", "--json"]));
    assert_eq!(done["name"], "local");
    assert_eq!(done["proxy"], "http://localhost:8880");
    assert_eq!(done["roles"], "sensei,dev");
    assert_eq!(
        m.settings(),
        "SPILLWAY_ENV_NAME=local\nSPILLWAY_OPERATOR=Jane Doe\nSPILLWAY_ROLES=sensei,dev\n"
    );
    let unit = m.read(m.home(UNIT));
    for line in [
        "Image=0123abcd",
        "Network=edge",
        "PublishPort=127.0.0.1:8880:8080",
    ] {
        assert!(unit.lines().any(|l| l == line), "{line}: {unit}");
    }
    assert!(m.read(m.home(CONFIG)).contains("address: \":8080\""));
    assert!(m.home(".config/spillway/traefik/routes").is_dir());
    let log = m.read(m.path("log"));
    for part in [
        "network create --label",
        "pull --quiet docker.io/library/traefik:v3",
        "systemctl --user daemon-reload",
        "systemctl --user restart traefik.service",
        "systemctl --user restart spillway-env-metrics.service",
        "localhost:8880:127.0.0.1",
    ] {
        assert!(log.contains(part), "{part}: {log}");
    }

    // Again, with a change: what is not asked for is kept.
    let o = m.cli(&["setup", "--port", "9000"]);
    assert_eq!(o.status.code(), Some(0), "{:?}", o);
    assert!(m.settings().contains("SPILLWAY_OPERATOR=Jane Doe\n"));
    assert!(m.settings().contains("SPILLWAY_PROXY_PORT=9000\n"));
    assert!(m.read(m.home(UNIT)).contains("127.0.0.1:9000:8080"));

    let info = data(&m.rpc("environment.info", json!({})));
    assert_eq!(info["kind"], "local");
    assert_eq!(info["roles"], json!(["sensei", "dev"]));
    assert_eq!(info["limits"]["editable"], true);
    let checks = data(&m.rpc("environment.check", json!({})));
    let proxy = checks["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "proxy")
        .unwrap();
    // The fake engine lists no network.
    assert_eq!(proxy["ok"], false, "{proxy}");
}

#[test]
fn setup_refuses_what_it_did_not_make_and_changes_nothing() {
    for (file, text) in [
        (UNIT, "[Container]\nImage=mine\n"),
        (CONFIG, "entryPoints: {}\n"),
        (".config/systemd/user/traefik.service", "[Service]\n"),
        (
            ".config/systemd/user/spillway-env-metrics.service",
            "[Service]\n",
        ),
    ] {
        let m = Machine::new();
        m.write(m.home(file), text);
        failure(&m.cli(&["setup", "--json"]), "not_permitted");
        assert_eq!(m.read(m.home(file)), text);
        assert!(!m.home(SETTINGS).exists(), "{file}");
        assert!(!m.read(m.path("log")).contains("restart"), "{file}");
    }
    // A proxy running without a unit of ours.
    let m = Machine::new();
    m.program("systemctl", "exit 0");
    failure(&m.cli(&["setup", "--json"]), "not_permitted");
    assert!(!m.home(UNIT).exists());
}

#[test]
fn setup_is_for_local_environments_and_the_command_line() {
    let m = Machine::new();
    failure(&m.rpc("setup", json!({})), "unknown_command");
    let o = m.cli(&["setup", "--port", "0", "--json"]);
    failure(&o, "invalid_request");
    m.write(
        m.path("root/etc/spillway/environment.conf"),
        "SPILLWAY_ENV_NAME=dev-server-1\n",
    );
    failure(&m.cli(&["setup", "--json"]), "not_permitted");
    assert!(!m.home(SETTINGS).exists() && !m.home(UNIT).exists());
}

#[test]
fn setup_writes_the_runner_only_when_given_and_never_replaces_a_value() {
    let m = Machine::new();
    data(&m.cli(&["setup", "--json"]));
    assert!(!m.settings().contains("SPILLWAY_RUNNER"));
    data(&m.cli(&["setup", "--runner", "runner-1", "--json"]));
    assert!(m.settings().contains("SPILLWAY_RUNNER=runner-1\n"));
    let o = m.cli(&["setup", "--runner", "runner-2", "--json"]);
    data(&o);
    assert!(String::from_utf8_lossy(&o.stderr).contains("kept"));
    assert!(m.settings().contains("SPILLWAY_RUNNER=runner-1\n"));

    m.write(m.home(SETTINGS), "SPILLWAY_ROLES=runner\n");
    data(&m.cli(&["setup", "--json"]));
    assert!(m.settings().contains("SPILLWAY_ROLES=runner\n"));
    failure(
        &m.cli(&["setup", "--runner", "Not Valid", "--json"]),
        "invalid_request",
    );
}

#[test]
fn root_adds_the_missing_roles_and_runner_of_a_remote_environment() {
    let m = Machine::new();
    let file = m.path("root/etc/spillway/environment.conf");
    m.write(file.clone(), "# mine\nSPILLWAY_ENV_NAME=dev-server-1\n");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    let root = |args: &[&str]| {
        let mut command = m.command(args);
        command.env("SPILLWAY_TEST_UID", "0").output().unwrap()
    };
    let done = data(&root(&["setup", "--json"]));
    assert_eq!(
        (&done["roles"], &done["runner"]),
        (&json!("dev"), &json!(null))
    );
    let text = "# mine\nSPILLWAY_ENV_NAME=dev-server-1\nSPILLWAY_ROLES=dev\n";
    assert_eq!(m.read(file.clone()), text);
    let mode = fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o644);

    data(&root(&["setup", "--runner", "runner-1", "--json"]));
    data(&root(&["setup", "--runner", "runner-2", "--json"]));
    assert_eq!(
        m.read(file.clone()),
        format!("{text}SPILLWAY_RUNNER=runner-1\n")
    );
    failure(
        &root(&["setup", "--name", "other", "--json"]),
        "invalid_request",
    );
    // Nothing of a workstation is made, and the account cannot do it.
    assert!(!m.home(SETTINGS).exists() && !m.home(UNIT).exists());
    failure(&m.cli(&["setup", "--json"]), "not_permitted");
}

#[test]
fn root_does_not_set_up_a_local_environment() {
    let m = Machine::new();
    let mut command = m.command(&["setup", "--json"]);
    let o = command.env("SPILLWAY_TEST_UID", "0").output().unwrap();
    failure(&o, "not_permitted");
    assert!(!m.home(SETTINGS).exists() && !m.home(UNIT).exists());
}

#[test]
fn a_proxy_that_does_not_answer_is_a_failure() {
    let m = Machine::new();
    m.program("curl", "printf 000");
    let error = failure(&m.cli(&["setup", "--json"]), "runtime_error");
    assert!(error["message"]
        .as_str()
        .unwrap()
        .contains("127.0.0.1:8880"));
}

/// What the desktop application does: it approves the commands it showed, among all those of the
/// project.
#[test]
fn a_copy_approves_only_the_commands_it_holds() {
    let m = Machine::new();
    m.write(m.home(SETTINGS), "SPILLWAY_ENV_NAME=local\n");
    m.project();
    let pending = || {
        let review = data(&m.rpc("project.review", json!({"pending": true})));
        review["commands"].as_array().unwrap().clone()
    };
    let all = pending();
    assert!(all.len() > 1, "{all:?}");
    let words = |actor: &str| {
        let copy = json!({ "commands": [all[0]] }).to_string();
        m.write(m.path("copy.json"), &copy);
        let copy = m.path("copy.json").display().to_string();
        ["project", "approve", "--from", &copy, "--actor", actor]
            .map(str::to_string)
            .to_vec()
    };
    let cli = |actor: &str, more: &[&str]| {
        let words = words(actor);
        let words = words.iter().map(String::as_str);
        m.cli(&words.chain(more.iter().copied()).collect::<Vec<_>>())
    };
    let copy = [all[0].clone()];
    let copy: Vec<spillway_common::approval::Reviewed> =
        serde_json::from_value(json!(copy)).unwrap();
    let fingerprint = spillway_common::approval::batch_fingerprint(&copy);
    let given = ["--fingerprint", &fingerprint, "--json"];
    failure(&cli("orchestrator", &given), "not_permitted");
    let wrong = ["--fingerprint", "0", "--json"];
    failure(&cli("operator", &wrong), "command_not_approved");
    assert_eq!(pending().len(), all.len());
    assert_eq!(data(&cli("operator", &given))["approved"], true);
    let left = pending();
    assert_eq!(left.len(), all.len() - 1);
    assert!(left.iter().all(|c| c["command"] != all[0]["command"]));
}

#[test]
fn a_workspace_gets_a_local_url_with_the_port_without_a_domain() {
    let m = Machine::new();
    m.write(m.home(SETTINGS), "SPILLWAY_ENV_NAME=local\n");
    m.project();
    let mut args = vec![
        "project", "approve", "demo", "--actor", "operator", "--json",
    ];
    let shown = data(&m.cli(&args));
    args.extend(["--fingerprint", shown["fingerprint"].as_str().unwrap()]);
    data(&m.cli(&args));
    m.program(
        "curl",
        &format!("echo \"$*\" >> '{}'; printf 200", m.path("log").display()),
    );
    let workspace = data(&m.rpc("workspace.up", json!({"repo": "demo", "branch": "feat"})));
    let url = "http://demo-feat.localhost:8880";
    assert_eq!(workspace["url"], url);
    let received = m.read(m.path("received"));
    for line in [
        format!("SPILLWAY_WORKSPACE_URL={url}"),
        "SPILLWAY_WORKSPACE_HOST=demo-feat.localhost".into(),
    ] {
        assert!(received.lines().any(|l| l == line), "{line}: {received}");
    }
    let route = m.read(m.home(".config/spillway/traefik/routes/ws-demo-feat.yml"));
    assert!(route.contains("Host(`demo-feat.localhost`)") && route.contains("[web]"));
    assert!(m
        .read(m.path("log"))
        .contains("demo-feat.localhost:8880:127.0.0.1"));

    let routes = data(&m.rpc("route.list", json!({"probe": true})));
    assert_eq!(routes["routes"][0]["url"], url);
    assert_eq!(routes["routes"][0]["status"], 200);
    // The URL with its port names the route.
    failure(
        &m.rpc("route.remove", json!({"address": url})),
        "route_in_use",
    );
}

#[test]
fn request_limit_writes_the_local_file_within_the_usage_and_the_ceiling() {
    let m = Machine::new();
    let limit = |args| m.rpc("environment.request-limit", args);
    failure(&limit(json!({"max_workspaces": 6})), "not_configured");
    m.write(
        m.home(SETTINGS),
        "# mine\nSPILLWAY_ENV_NAME=local\nMAX_WORKSPACES=2\nSPILLWAY_ROLES=dev,runner\n",
    );
    let done = data(&limit(json!({"max_workspaces": 6})));
    assert_eq!(done["limits"]["max_workspaces"], 6);
    assert_eq!(
        m.settings(),
        "# mine\nSPILLWAY_ENV_NAME=local\nSPILLWAY_MAX_WORKSPACES=6\n\
         SPILLWAY_ROLES=dev,runner\n"
    );
    let o = m.cli(&["environment", "request-limit", "--max-runs", "3"]);
    assert_eq!(o.status.code(), Some(0), "{o:?}");
    assert!(String::from_utf8_lossy(&o.stdout).contains("MAX RUNS"));

    let before = m.settings();
    let error = failure(&limit(json!({"max_runs": 5})), "limit_above_ceiling");
    assert_eq!(error["details"]["ceiling"], 4);
    for name in ["a", "b"] {
        let file = format!(".local/state/spillway/workspaces/{name}.workspace");
        m.write(m.home(&file), "");
    }
    let error = failure(&limit(json!({"max_workspaces": 1})), "invalid_request");
    assert_eq!(error["details"]["workspaces"], 2);
    failure(&limit(json!({})), "invalid_request");
    assert_eq!(m.settings(), before);

    m.write(m.home(SETTINGS), "SPILLWAY_ENV_NAME=local\n");
    failure(&limit(json!({"max_runs": 1})), "invalid_request");
    m.write(
        m.path("root/etc/spillway/environment.conf"),
        "SPILLWAY_ENV_NAME=dev-server-1\n",
    );
    // A remote one only takes a request, and here the service is not installed.
    failure(&limit(json!({"max_workspaces": 4})), "not_configured");
}

#[test]
fn the_trusted_repositories_are_a_setting_that_only_the_operator_changes() {
    let m = Machine::new();
    let trust = |words: &[&str]| m.cli(&[&["trust"], words, &["--json"]].concat());
    let operator = |verb: &str, repo: &str| trust(&[verb, repo, "--actor", "operator"]);
    let demo = "github.com/acme/demo";
    failure(&operator("add", demo), "not_configured");
    m.write(m.home(SETTINGS), "# mine\nSPILLWAY_ENV_NAME=laptop\n");
    failure(&trust(&["add", demo]), "not_permitted");
    let args = json!({"repository": demo});
    failure(&m.rpc("trust.add", args), "not_permitted");

    data(&operator("add", demo));
    let done = data(&operator("add", "gitlab.com/a/b/c"));
    assert_eq!(
        done,
        json!({"repositories": [demo, "gitlab.com/a/b/c"], "source": "settings",
               "shared": true, "problem": null})
    );
    assert_eq!(
        m.settings(),
        "# mine\nSPILLWAY_ENV_NAME=laptop\n\
         SPILLWAY_TRUSTED_REPOS=github.com/acme/demo,gitlab.com/a/b/c\n"
    );
    data(&operator("remove", "gitlab.com/a/b/c"));
    let done = data(&operator("remove", demo));
    assert_eq!(done["repositories"], json!([]));
    assert_eq!(m.settings(), "# mine\nSPILLWAY_ENV_NAME=laptop\n");

    // A value that cannot be read is not written over.
    let wrong = "SPILLWAY_TRUSTED_REPOS=what\n";
    m.write(m.home(SETTINGS), wrong);
    failure(&operator("add", demo), "not_configured");
    assert_eq!(m.settings(), wrong);
}

const PROVIDERS: &str = ".config/spillway/providers.toml";

/// Under `provider.*`, as the operator.
fn as_operator(m: &Machine, command: &str, args: Value) -> Output {
    let request = json!({"contract": 1, "command": command, "actor": "operator", "args": args});
    let mut child = m.command(&["rpc"]).stdin(Stdio::piped()).spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(request.to_string().as_bytes()).unwrap();
    drop(stdin);
    child.wait_with_output().unwrap()
}

fn mode(path: PathBuf) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn a_provider_is_previewed_added_tested_changed_and_removed() {
    let m = Machine::new();
    data(&m.cli(&["setup", "--operator", "Jane Doe", "--json"]));
    m.write(
        m.home(PROVIDERS),
        "# mine\n[providers.other]\ncommand = [\"other\"]\n",
    );
    m.program("agent", "exit 0");
    write_executable(
        &m.home(".local/bin/tool"),
        "#!/bin/sh\ntouch \"$HOME/ran\"\n",
    );
    let look = json!({"look_for": ["agent", "~/.local/bin/tool", "not-there"]});
    let empty = data(&m.rpc("provider.show", look));
    // Installed, and not declared: found, never run.
    assert_eq!(empty["found"][1]["name"], "~/.local/bin/tool");
    assert_eq!(empty["found"][1]["path"], json!(m.home(".local/bin/tool")));
    assert_eq!(empty["found"].as_array().unwrap().len(), 2);
    assert!(!m.home("ran").exists());
    assert_eq!(empty["editable"], true);
    assert_eq!(empty["providers"][0]["provider"], "other");

    let mut provider = json!({
        "provider": "example", "command": ["agent", "--model", "{model}"], "test": ["agent"],
        "models": {"acme/one@1": "one-1"}, "quota": null, "note": "Prompts are recorded",
        "container": {"program": "~/agent", "command": ["/agent", "{model}"],
                      "key": "EXAMPLE_KEY", "key_file": "~/.config/spillway/keys/example"},
        "domains": ["api.example.com"], "dry_run": true,
    });
    // A preview says all of it, writes nothing, and is open to any actor.
    let before = m.read(m.home(PROVIDERS));
    let preview = data(&m.rpc("provider.set", provider.clone()));
    assert_eq!(preview["written"], false);
    assert_eq!(preview["domains_added"], json!(["api.example.com"]));
    assert_eq!(m.read(m.home(PROVIDERS)), before);
    assert!(!m.home(".config/spillway/egress.toml").exists());

    provider["dry_run"] = json!(false);
    failure(&m.rpc("provider.set", provider.clone()), "not_permitted");
    let done = data(&as_operator(&m, "provider.set", provider.clone()));
    assert_eq!(done["section"], preview["section"]);
    let after = m.read(m.home(PROVIDERS));
    assert!(after.starts_with(&before), "{after}");
    assert!(
        after.contains(preview["section"].as_str().unwrap().trim()),
        "{after}"
    );
    assert_eq!(mode(m.home(PROVIDERS)), 0o600);
    assert_eq!(
        m.read(m.home(".config/spillway/egress.toml")).trim(),
        "domains = [\"api.example.com\"]"
    );

    let key = "not-a-real-key-0123456789";
    let container =
        |m: &Machine| data(&m.rpc("provider.show", json!({})))["providers"][0]["container"].clone();
    assert_eq!(container(&m)["key_readable"], false);
    let kept = json!({"provider": "example", "key": format!("{key}\n")});
    failure(&m.rpc("provider.set-key", kept.clone()), "not_permitted");
    data(&as_operator(&m, "provider.set-key", kept));
    let file = m.home(".config/spillway/keys/example");
    assert_eq!(
        (m.read(file.clone()).as_str(), mode(file.clone())),
        (key, 0o600)
    );
    let shown = data(&m.rpc("provider.show", json!({})));
    assert_eq!(container(&m)["key_readable"], true);
    // Neither the answer nor the journal of the calls holds the key.
    assert!(!shown.to_string().contains(key));
    let journal = m.read(m.home(".local/state/spillway/calls.jsonl"));
    assert!(
        journal.contains("provider.set-key") && !journal.contains(key),
        "{journal}"
    );
    assert!(!journal.contains("--model"), "{journal}");

    let tested = data(&m.rpc(
        "provider.check",
        json!({"test": true, "provider": "example"}),
    ));
    assert_eq!(tested["providers"][0]["responds"], true);

    // Another change replaces the provider whole, and adds no domain twice.
    provider["note"] = Value::Null;
    let changed = data(&as_operator(&m, "provider.set", provider));
    assert_eq!(changed["domains_added"], json!([]));
    assert!(!m.read(m.home(PROVIDERS)).contains("recorded"));

    failure(
        &m.rpc("provider.remove", json!({"provider": "example"})),
        "not_permitted",
    );
    let gone = data(&as_operator(
        &m,
        "provider.remove",
        json!({"provider": "example"}),
    ));
    assert_eq!(gone["key_removed"], true);
    assert!(!file.exists());
    assert_eq!(m.read(m.home(PROVIDERS)), before);
    let again = as_operator(&m, "provider.remove", json!({"provider": "example"}));
    failure(&again, "invalid_request");
}

#[test]
fn a_provider_and_its_key_go_through_the_command_line_without_being_arguments() {
    let m = Machine::new();
    data(&m.cli(&["setup", "--operator", "Jane Doe", "--json"]));
    let described = m.path("example.json");
    m.write(described.clone(), r#"{"command": ["agent", "{model}"]}"#);
    let from = described.display().to_string();
    let preview = m.cli(&["provider", "set", "example", "--from", &from, "--dry-run"]);
    let text = String::from_utf8_lossy(&preview.stdout).into_owned();
    assert!(text.contains("[providers.example]"), "{text}");
    assert!(!m.home(PROVIDERS).exists());
    let operator = ["--actor", "operator", "--json"];
    data(
        &m.cli(
            &[
                &["provider", "set", "example", "--from", &from][..],
                &operator,
            ]
            .concat(),
        ),
    );
    assert!(m.read(m.home(PROVIDERS)).contains("[providers.example]"));

    let mut child = m
        .command(&[&["provider", "set-key", "example"][..], &operator].concat())
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"abc\n").unwrap();
    data(&child.wait_with_output().unwrap());
    assert_eq!(m.read(m.home(".config/spillway/keys/example")), "abc");
    data(&m.cli(&[&["provider", "remove", "example"][..], &operator].concat()));
    failure(
        &m.cli(&["provider", "set", "example", "--json"]),
        "invalid_request",
    );
}

#[test]
fn a_file_that_cannot_be_used_is_not_overwritten() {
    let m = Machine::new();
    data(&m.cli(&["setup", "--operator", "Jane Doe", "--json"]));
    let args = json!({"provider": "example", "command": ["agent"]});
    for broken in [
        "providers = 3\n",
        "[providers.x]\ncommand = []\n",
        "not toml",
    ] {
        m.write(m.home(PROVIDERS), broken);
        failure(
            &as_operator(&m, "provider.set", args.clone()),
            "not_configured",
        );
        assert_eq!(m.read(m.home(PROVIDERS)), broken);
    }
}
