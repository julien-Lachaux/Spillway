//! End-to-end tests of the collection of the journals over SSH and of `routing schedule`, with
//! a fake `ssh` and `systemctl` on `PATH` and a throwaway home folder.
#![cfg(unix)]

#[path = "../../spillway-common/tests/support/executable.rs"]
mod executable;

use executable::write_executable;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::{json, Value};

const BIN: &str = env!("CARGO_BIN_EXE_spillway");

struct Home(tempfile::TempDir);

impl Home {
    fn new() -> Self {
        let home = Self(tempfile::tempdir().unwrap());
        home.write(
            "config/spillway/routing.toml",
            "format = 1\n[[levels]]\nnumber = 1\nmeaning = \"l\"\n\
             [[levels]]\nnumber = 2\nmeaning = \"h\"\n\
             [[models]]\nid = \"acme/m@1\"\nprovider = \"acme\"\naccess = \"free\"\nlevel = 1\n\
             [[models]]\nid = \"acme/top@1\"\nprovider = \"acme\"\naccess = \"free\"\nlevel = 2\n\
             validation = true\n",
        );
        // Each destination answers with the file of its name; the rest is unreachable.
        home.program(
            "ssh",
            "printf '%s\\n' \"$*\" >> \"$HOME/ssh.args\"\n\
             while [ \"$1\" != -- ]; do shift; done\n\
             cat > \"$HOME/$2.request\"\n\
             case \"$2\" in\n\
             slow) exec sleep 30 ;;\n\
             flood) exec head -c 20000000 /dev/zero ;;\n\
             esac\n\
             if [ -f \"$HOME/answers/$2\" ]; then cat \"$HOME/answers/$2\"; exit 0; fi\n\
             echo \"ssh: Could not resolve hostname $2\" >&2\nexit 255",
        );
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

    fn list(&self, text: &str) {
        self.write("config/spillway/environments.toml", text);
        self.mode("config/spillway/environments.toml", 0o600);
    }

    fn mode(&self, relative: &str, mode: u32) {
        fs::set_permissions(self.path(relative), fs::Permissions::from_mode(mode)).unwrap();
    }

    fn run(&self, args: &[&str]) -> Output {
        // Generous: only the test of the time limit waits for it, and machines can be loaded.
        self.run_limited(args, "60000")
    }

    fn run_limited(&self, args: &[&str], ssh_limit_ms: &str) -> Output {
        Command::new(BIN)
            .arg("routing")
            .args(args)
            .env_clear()
            .env("HOME", self.0.path())
            .env("XDG_CONFIG_HOME", self.path("config"))
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.path("bin").display()),
            )
            .env("SPILLWAY_TEST_SSH_LIMIT_MS", ssh_limit_ms)
            .output()
            .expect("the binary runs")
    }
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).expect("UTF-8")
}

#[track_caller]
fn ok(o: &Output) -> &str {
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    text(&o.stdout)
}

fn recent() -> String {
    (jiff::Timestamp::now() - jiff::SignedDuration::from_hours(24)).to_string()
}

fn start(id: &str) -> Value {
    json!({"v":1,"event":"start","id":id,"at":recent(),"task":"T1","repo":"acme/demo",
           "type":"code","level":1,"model":"acme/m@1","agent":"dev-back","language":"rust",
           "lane":"agent","picked_by":"matrix"})
}

fn answer(events: &[Value], skipped: u64) -> String {
    let data = json!({"events": events, "skipped": skipped});
    format!("{}\n", json!({"ok": true, "contract": 1, "data": data}))
}

#[test]
fn environments_are_collected_merged_and_deduplicated() {
    let home = Home::new();
    let shared = start("a-local");
    home.write(
        ".local/state/spillway/attempts.jsonl",
        &format!("{shared}\n"),
    );
    home.write(
        "answers/dev-server-1",
        &answer(
            &[shared.clone(), start("a-one"), json!({"v":1,"event":"bad"})],
            2,
        ),
    );
    home.write("answers/agent@dev-server-2", &answer(&[start("a-two")], 0));
    home.list("environments = [\"dev-server-1\"]\n");
    let o = home.run(&[
        "review",
        "--json",
        "--env",
        "agent@dev-server-2",
        "--env",
        "dev-server-1",
    ]);
    let report: Value = serde_json::from_str(ok(&o)).unwrap();
    assert_eq!(report["journals"], 3);
    assert_eq!(report["attempts_read"], 3);
    assert_eq!(report["skipped_lines"], 3);
    assert_eq!(
        report["environments"],
        json!([
            {"destination": "agent@dev-server-2", "collected": true, "events": 1,
             "skipped_lines": 0, "error": null},
            {"destination": "dev-server-1", "collected": true, "events": 2,
             "skipped_lines": 3, "error": null},
        ])
    );
    let args = home.read("ssh.args");
    assert!(
        args.contains("-a -x -T -o ClearAllForwardings=yes -o BatchMode=yes -o ConnectTimeout=15 "),
        "{args}"
    );
    assert!(
        args.contains(" -- dev-server-1 spillway-env rpc\n"),
        "{args}"
    );
    for option in [
        "ForwardAgent=no",
        "PermitLocalCommand=no",
        "ControlMaster=no",
        "ControlPath=none",
    ] {
        assert!(args.lines().all(|l| l.contains(option)), "{option}: {args}");
    }
    assert_eq!(args.lines().count(), 2, "each destination once");
    let request: Value = serde_json::from_str(&home.read("dev-server-1.request")).unwrap();
    assert_eq!(request["command"], "journal.export");
    assert_eq!(request["contract"], 1);
    assert_eq!(request["args"]["since"].as_str().unwrap().len(), 10);
}

#[test]
fn an_environment_that_cannot_be_collected_is_named_in_every_format() {
    let home = Home::new();
    home.write(
        "answers/old-server",
        "{\"ok\":false,\"contract\":1,\"error\":{\"code\":\"unknown_command\",\"message\":\"m\"}}\n",
    );
    home.write("answers/garbled", "welcome\u{1b}[2J\n");
    home.list("environments = [\"gone\", \"old-server\", \"garbled\", \"flood\"]\n");
    for format in ["table", "markdown", "json"] {
        let o = home.run(&["review", "--format", format]);
        let out = ok(&o);
        for name in ["gone", "old-server", "garbled", "flood"] {
            assert!(out.contains(name), "{format}: {name}\n{out}");
        }
        for why in [
            "Could not resolve hostname",
            "update it",
            "no result",
            "larger than",
        ] {
            assert!(out.contains(why), "{format}: {why}\n{out}");
        }
        assert!(!out.contains('\u{1b}'));
    }
    let o = home.run(&["review", "--json"]);
    let report: Value = serde_json::from_str(ok(&o)).unwrap();
    assert_eq!(report["journals"], 1, "only the local one was read");
    let o = home.run(&["proposals"]);
    assert!(ok(&o).contains("not collected: gone old-server"));
}

#[test]
fn an_environment_that_does_not_answer_in_time_is_not_collected() {
    let home = Home::new();
    let o = home.run_limited(&["review", "--json", "--env", "slow"], "500");
    let report: Value = serde_json::from_str(ok(&o)).unwrap();
    assert_eq!(report["environments"][0]["collected"], false);
    let why = report["environments"][0]["error"].as_str().unwrap();
    assert!(why.starts_with("no answer within"), "{why}");
}

#[test]
fn a_bad_destination_or_list_stops_before_any_connection() {
    let home = Home::new();
    for destination in ["-oProxyCommand=id", "a b", ""] {
        let o = home.run(&["review", "--env", destination]);
        assert_eq!(o.status.code(), Some(2), "{destination:?}");
    }
    home.list("environments = [\"dev-server-1\", \"-v\"]\n");
    assert_eq!(home.run(&["review"]).status.code(), Some(2));
    home.list("environment = []\n");
    assert_eq!(home.run(&["review"]).status.code(), Some(2));
    home.list("environments = [\"dev-server-1\"]\n");
    home.mode("config/spillway/environments.toml", 0o644);
    let o = home.run(&["review"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(text(&o.stderr).contains("chmod 600"));
    assert_eq!(home.read("ssh.args"), "");
}

#[test]
fn named_journals_leave_the_list_aside() {
    let home = Home::new();
    home.list("environments = [\"dev-server-1\"]\n");
    home.write("j.jsonl", "");
    let journal = home.path("j.jsonl");
    ok(&home.run(&["review", "--file", journal.to_str().unwrap()]));
    assert_eq!(home.read("ssh.args"), "");
}

// --- schedule ----------------------------------------------------------------

const SERVICE: &str = "config/systemd/user/spillway-routing-review.service";
const TIMER: &str = "config/systemd/user/spillway-routing-review.timer";

fn with_systemd() -> Home {
    let home = Home::new();
    home.program(
        "systemctl",
        "printf '%s\\n' \"$*\" >> \"$HOME/systemctl.args\"\n\
         case \"$2\" in is-enabled) echo enabled ;; is-active) echo active ;; \
         show) echo success ;; esac",
    );
    home
}

#[test]
fn the_timer_is_installed_once_reported_and_removed() {
    let home = with_systemd();
    assert!(ok(&home.run(&["schedule", "status"])).starts_with("Not scheduled"));
    ok(&home.run(&["schedule", "install"]));
    let service = home.read(SERVICE);
    assert!(
        service.contains(&format!("ExecStart=\"{BIN}\" routing review\n")),
        "{service}"
    );
    assert!(
        service.contains("Environment=\"XDG_CONFIG_HOME="),
        "{service}"
    );
    assert!(home.read(TIMER).contains("Persistent=true"));
    let calls = home.read("systemctl.args");
    assert!(calls.contains("--user enable --now spillway-routing-review.timer"));
    assert!(calls.contains("--user restart"));

    fs::remove_file(home.path("systemctl.args")).unwrap();
    ok(&home.run(&["schedule", "install"]));
    assert!(
        !home.read("systemctl.args").contains("restart"),
        "nothing changed"
    );
    assert_eq!(home.read(SERVICE), service);
    assert!(ok(&home.run(&["schedule", "status"])).contains("enabled, active"));

    ok(&home.run(&["schedule", "remove"]));
    assert!(!home.path(SERVICE).exists() && !home.path(TIMER).exists());
    assert!(home.read("systemctl.args").contains("disable --now"));
    assert!(ok(&home.run(&["schedule", "remove"])).contains("nothing to remove"));
}

#[test]
fn without_systemd_nothing_is_written_and_it_says_so() {
    let home = Home::new();
    home.program("systemctl", "echo 'Failed to connect to bus' >&2; exit 1");
    for verb in ["install", "status"] {
        let o = home.run(&["schedule", verb]);
        assert_eq!(o.status.code(), Some(1), "{verb}");
        assert!(text(&o.stderr).contains("systemd user services are not available"));
    }
    assert!(!home.path("config/systemd").exists());
}

#[test]
fn a_unit_written_by_someone_else_is_left_alone() {
    let home = with_systemd();
    home.write(TIMER, "[Timer]\n");
    for verb in ["install", "remove"] {
        assert_eq!(
            home.run(&["schedule", verb]).status.code(),
            Some(1),
            "{verb}"
        );
    }
    assert_eq!(home.read(TIMER), "[Timer]\n");
    assert!(!home.path(SERVICE).exists());
    assert_eq!(home.run(&["schedule"]).status.code(), Some(2));
}

#[test]
fn a_flood_of_refused_events_is_summed_up() {
    let home = Home::new();
    let mut events = vec![json!(0); 1000];
    events.push(start("a-one"));
    home.write("answers/hostile", &answer(&events, 0));
    home.write("answers/other", &answer(&[json!(0)], 0));
    let o = home.run(&["review", "--json", "--env", "hostile", "--env", "other"]);
    let report: Value = serde_json::from_str(ok(&o)).unwrap();
    assert_eq!(report["skipped_lines"], 1001);
    let warnings = text(&o.stderr);
    assert!(
        warnings.lines().count() < 40,
        "{}",
        warnings.lines().count()
    );
    assert!(
        warnings.contains("of hostile: 980 more lines ignored"),
        "{warnings}"
    );
    assert!(warnings.contains("of other line 1 ignored"), "{warnings}");
}
