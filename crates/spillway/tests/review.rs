//! End-to-end tests of `spillway routing review` and `proposals`, against the built binary,
//! on a throwaway home folder.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{json, Value};

const BIN: &str = env!("CARGO_BIN_EXE_spillway");

fn run(home: &Path, args: &[&str]) -> Output {
    Command::new(BIN)
        .arg("routing")
        .args(args)
        .env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("APPDATA", home.join("config"))
        .output()
        .expect("the binary runs")
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).expect("UTF-8")
}

#[track_caller]
fn ok(o: &Output) -> &str {
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    text(&o.stdout)
}

fn matrix() -> String {
    let mut out = String::from("format = 1\n");
    for n in 1..=4 {
        let _ = writeln!(out, "[[levels]]\nnumber = {n}\nmeaning = \"l\"");
    }
    for (name, level, access) in [
        ("one", 1, "free"),
        ("good", 2, "subscription"),
        ("weak", 2, "subscription"),
        ("cheap", 2, "subscription"),
        ("flaky", 2, "free"),
        ("above", 3, "free"),
        ("top", 4, "subscription"),
    ] {
        let _ = writeln!(
            out,
            "[[models]]\nid = \"acme/{name}@1\"\nprovider = \"acme\"\naccess = \"{access}\"\n\
             level = {level}\nvalidation = {}",
            level == 4
        );
    }
    out
}

/// Journal lines, all of yesterday unless said otherwise.
struct Journal {
    lines: String,
    count: u32,
    day: jiff::Timestamp,
}

struct Run {
    model: &'static str,
    level: u32,
    outcome: &'static str,
    verdict: &'static str,
    tokens: u64,
    picked_by: &'static str,
}

const OK: Run = Run {
    model: "",
    level: 2,
    outcome: "done",
    verdict: "accepted",
    tokens: 100,
    picked_by: "matrix",
};

impl Journal {
    fn new() -> Self {
        Self {
            lines: String::new(),
            count: 0,
            day: jiff::Timestamp::now() - jiff::SignedDuration::from_hours(48),
        }
    }

    fn event(&mut self, value: Value) {
        let _ = writeln!(self.lines, "{value}");
    }

    fn attempt(&mut self, task: &str, hours: i64, run: &Run) -> String {
        self.count += 1;
        let id = format!("a-{:04}", self.count);
        let at = (self.day + jiff::SignedDuration::from_hours(hours)).to_string();
        self.event(
            json!({"v":1,"event":"start","id":id,"at":at,"task":task,"repo":"acme/demo",
            "type":"code","level":run.level,"model":format!("acme/{}@1", run.model),
            "agent":"dev-back","language":"rust","lane":"agent","picked_by":run.picked_by}),
        );
        self.event(
            json!({"v":1,"event":"finish","id":id,"at":at,"outcome":run.outcome,
            "tests_first_pass":true,"attempts":1,"escalated":false,
            "tokens_in":run.tokens,"tokens_out":0}),
        );
        if run.outcome == "done" {
            self.event(
                json!({"v":1,"event":"review","id":id,"at":at,"verdict":run.verdict,
                "reviewer":"operator"}),
            );
        }
        id
    }

    fn many(&mut self, run: Run) {
        for _ in 0..10 {
            let task = format!("T{}", self.count);
            self.attempt(&task, 0, &run);
        }
    }
}

/// A history with one proposal of each kind.
fn history() -> Journal {
    let mut j = Journal::new();
    j.many(Run {
        model: "good",
        ..OK
    });
    j.many(Run {
        model: "weak",
        verdict: "rejected",
        ..OK
    });
    // Six of ten: cheap, and keeps the median of the level under `good`.
    for (n, verdict) in (0..10).map(|n| (n, if n < 6 { "accepted" } else { "rejected" })) {
        let run = Run {
            model: "cheap",
            tokens: 10,
            verdict,
            ..OK
        };
        j.attempt(&format!("C{n}"), 0, &run);
    }
    j.many(Run {
        model: "flaky",
        outcome: "quota",
        ..OK
    });
    j.many(Run {
        model: "above",
        level: 3,
        ..OK
    });
    j.many(Run {
        model: "newcomer",
        picked_by: "operator",
        ..OK
    });
    // Out of quota, then the same task two days later.
    let quota = Run {
        model: "one",
        level: 1,
        outcome: "quota",
        ..OK
    };
    j.attempt("WAIT", -48, &quota);
    j.attempt(
        "WAIT",
        0,
        &Run {
            model: "one",
            level: 1,
            ..OK
        },
    );
    j
}

/// A home folder with the matrix, and `journal` as the local journal.
fn home(journal: Option<&str>) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config/spillway");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(config.join("routing.toml"), matrix()).unwrap();
    let state = dir.path().join(".local/state/spillway");
    std::fs::create_dir_all(&state).unwrap();
    if let Some(lines) = journal {
        std::fs::write(state.join("attempts.jsonl"), lines).unwrap();
    }
    (dir, state)
}

const KINDS: [&str; 6] = [
    "move-down",
    "move-up",
    "reorder",
    "place",
    "retire",
    "raise-load",
];

#[test]
fn json_holds_each_proposal_with_its_evidence() {
    let (home, _) = home(Some(&history().lines));
    let o = run(home.path(), &["review", "--json"]);
    let report: Value = serde_json::from_str(ok(&o)).unwrap();
    assert_eq!(report["contract"], 1);
    assert_eq!(report["journals"], 1);
    let proposals = report["proposals"].as_array().unwrap();
    for kind in KINDS {
        let p = proposals
            .iter()
            .find(|p| p["kind"] == kind)
            .unwrap_or_else(|| panic!("no {kind} in {proposals:#?}"));
        assert!(!p["attempts"].as_array().unwrap().is_empty(), "{kind}");
        assert!(!p["figures"].as_object().unwrap().is_empty(), "{kind}");
        assert!(!p["reason"].as_str().unwrap().is_empty(), "{kind}");
    }
    let subject = |kind: &str| {
        proposals
            .iter()
            .filter(|p| p["kind"] == kind)
            .map(|p| p["model"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(subject("move-down"), [json!("acme/weak@1")]);
    assert_eq!(subject("retire"), [json!("acme/flaky@1")]);
    assert_eq!(subject("place"), [json!("acme/newcomer@1")]);
    assert_eq!(subject("raise-load"), [Value::Null]);
    assert!(subject("move-up").contains(&json!("acme/good@1")));
    assert!(subject("reorder").contains(&json!("acme/cheap@1")));
    assert!(report["cells"][0]["agent"] == "dev-back" && report["models"][0]["agent"] == "all");
}

#[test]
fn table_and_markdown_say_every_proposal_in_words() {
    let (home, _) = home(Some(&history().lines));
    for format in ["table", "markdown"] {
        let o = run(home.path(), &["review", "--format", format]);
        let out = ok(&o);
        assert!(!out.contains('\u{1b}'));
        for words in [
            "move down",
            "move up",
            "reorder",
            "place",
            "retire",
            "raise load",
            "a-0001",
            "dev-back",
        ] {
            assert!(out.contains(words), "{format}: {words}\n{out}");
        }
    }
    let o = run(home.path(), &["review"]);
    assert!(ok(&o).contains("\nPROPOSALS\nNUMBER"));
}

#[test]
fn the_review_is_saved_listed_and_never_touches_the_matrix() {
    let (home, state) = home(Some(&history().lines));
    let o = run(home.path(), &["proposals"]);
    assert!(ok(&o).starts_with("No saved review"));

    ok(&run(home.path(), &["review"]));
    ok(&run(home.path(), &["review"]));
    let saved = state.join("routing-reviews");
    let mut names: Vec<String> = std::fs::read_dir(&saved)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names[0].ends_with(".json") && names[1].ends_with(".md"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&saved), 0o700);
        assert_eq!(mode(&saved.join(&names[0])), 0o600);
    }
    assert_eq!(
        std::fs::read_to_string(home.path().join("config/spillway/routing.toml")).unwrap(),
        matrix()
    );

    std::fs::write(saved.join("2020-01-01.json"), "not json\u{1b}").unwrap();
    let o = run(home.path(), &["proposals"]);
    let out = ok(&o);
    assert!(out.contains("move down: acme/weak@1, level 2"), "{out}");
    assert!(out.contains("2020-01-01: the report cannot be read"));
    let o = run(home.path(), &["proposals", "--json"]);
    let listed: Value = serde_json::from_str(ok(&o)).unwrap();
    assert_eq!(listed["reviews"][0]["readable"], true);
    assert_eq!(listed["reviews"][1]["readable"], false);
}

#[test]
fn journals_of_several_machines_make_one_report() {
    let (home, _) = home(None);
    let lines = history().lines;
    let all: Vec<&str> = lines.lines().collect();
    let (first, second) = all.split_at(all.len() / 2);
    let write = |name: &str, lines: &[&str]| {
        let path = home.path().join(name);
        std::fs::write(&path, lines.join("\n")).unwrap();
        path.to_str().unwrap().to_string()
    };
    let (a, b) = (write("a.jsonl", first), write("b.jsonl", second));
    let whole = write("whole.jsonl", &all);
    let proposals = |files: &[&str]| {
        let mut args = vec!["review", "--json"];
        for file in files {
            args.extend(["--file", file]);
        }
        let o = run(home.path(), &args);
        let report: Value = serde_json::from_str(ok(&o)).unwrap();
        report["proposals"].clone()
    };
    let merged = proposals(&[&b, &a, &b]);
    assert_eq!(merged, proposals(&[&whole]));
    assert_eq!(
        merged.as_array().unwrap().len(),
        proposals(&[&whole, &a]).as_array().unwrap().len()
    );
}

#[test]
fn an_empty_journal_has_no_proposal() {
    let (home, _) = home(None);
    let o = run(home.path(), &["review"]);
    let out = ok(&o);
    assert!(out.contains("No proposal."));
    assert!(out.contains("NOT ENOUGH DATA"));
}

#[test]
fn hostile_lines_are_reported_without_being_repeated() {
    let (home, _) = home(Some("secret\u{1b}[2J\n"));
    let o = run(home.path(), &["review"]);
    assert!(ok(&o).contains("1 line(s) ignored"));
    let err = text(&o.stderr);
    assert!(
        err.contains("line 1 ignored") && !err.contains("secret"),
        "{err}"
    );
}

#[test]
fn mistakes_exit_2_and_save_nothing() {
    let (home, state) = home(None);
    for args in [
        &["review", "--since", "yesterday"][..],
        &["review", "--format", "html"],
        &["review", "--format", "table", "--json"],
        &["review", "--file", "/no/such/journal"],
        &["review", "--matrix", "/no/such/routing.toml"],
        &["review", "--apply"],
        &["review", "--file"],
        &["proposals", "--file", "x"],
    ] {
        let o = run(home.path(), args);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(o.stdout.is_empty() && !o.stderr.is_empty(), "{args:?}");
    }
    assert!(!state.join("routing-reviews").exists());
    let o = run(home.path(), &["review", "--help"]);
    assert!(ok(&o).contains("Usage:"));
}

#[test]
fn a_review_never_reads_half_of_a_line_being_written() {
    use spillway_log::event::Event;
    use spillway_log::journal::Journal;

    let (home, state) = home(Some(&history().lines));
    let journal = state.join("attempts.jsonl");
    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let line = history()
                .lines
                .lines()
                .next()
                .unwrap()
                .replace("a-0001", "w-0");
            let mut n = 0;
            while !done.load(std::sync::atomic::Ordering::Relaxed) && n < 500 {
                n += 1;
                let line = line.replace("w-0", &format!("w-{n}"));
                let event = Event::from_line(line.as_bytes()).unwrap();
                Journal::open(&journal).unwrap().append(&event).unwrap();
            }
        });
        for _ in 0..5 {
            let o = run(home.path(), &["review", "--json"]);
            let report: Value = serde_json::from_str(ok(&o)).unwrap();
            assert_eq!(report["skipped_lines"], 0);
        }
        done.store(true, std::sync::atomic::Ordering::Relaxed);
    });
}
