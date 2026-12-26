//! End-to-end tests of `brief prompt` and `brief import`, on the built binary.

mod common;

use common::*;
use std::fs;
use std::io::Write;
use std::process::{Output, Stdio};

const DEFINITION: &str = ".spillway/project.toml";
const KEPT: &str = ".spillway/starting-prompt.md";
const ANSWER: &str =
    r#"{"languages": ["C"], "project": {"name": "demo-lib"}, "schema_version": 1}"#;

/// A project with its lock, before its definition exists.
fn project() -> Project {
    let p = Project::bare();
    p.write(".spillway/lock.toml", &lock(VERSION, &[]));
    p
}

fn read(p: &Project, path: &str) -> String {
    fs::read_to_string(p.root().join(path)).unwrap()
}

fn exists(p: &Project, path: &str) -> bool {
    p.root().join(path).symlink_metadata().is_ok()
}

/// Run with an answer in a file; checks what holds for every run.
fn import(p: &Project, answer: &str, options: &[&str]) -> Output {
    p.write("answer.json", answer);
    run(p, &[&["brief", "import", "answer.json"], options].concat())
}

fn run(p: &Project, args: &[&str]) -> Output {
    let o = p.run(args);
    for text in [stdout(&o), stderr(&o)] {
        assert!(!text.contains('\x1b'), "no ANSI sequence: {text}");
    }
    o
}

fn run_with_stdin(p: &Project, args: &[&str], input: &[u8]) -> Output {
    let mut child = p
        .command(BIN)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The command may stop reading at its limit: a closed pipe is fine.
    let _ = child.stdin.take().unwrap().write_all(input);
    child.wait_with_output().unwrap()
}

fn status(o: &Output) -> i32 {
    o.status.code().unwrap()
}

// brief prompt

#[test]
fn the_prompt_is_the_only_thing_on_stdout() {
    let p = project();
    let o = run(&p, &["brief", "prompt"]);
    assert_eq!(status(&o), 0);
    assert!(stdout(&o).starts_with("# Describe a project for Spillway\n"));
    assert!(stdout(&o).contains("### `/project/name` (required)"));
    assert_eq!(stderr(&o), "");
    assert!(!exists(&p, KEPT));

    let j = json(&run(&p, &["brief", "prompt", "--json"]));
    assert_eq!(j["ok"], true);
    assert_eq!(j["contract"], 1);
    assert_eq!(j["data"]["version"], VERSION);
    let prompt = j["data"]["prompt"].as_str().unwrap();
    assert_eq!(prompt, stdout(&o));
    assert!(j["data"]["starting_prompt"].is_null());
}

#[test]
fn the_starting_prompt_is_kept_as_it_is() {
    let p = project();
    let plain = stdout(&run(&p, &["brief", "prompt"]));
    p.write("idea.md", "An idea.\r\nété");
    let args = ["brief", "prompt", "--starting-prompt", "idea.md"];
    let o = run(&p, &args);
    assert_eq!(status(&o), 0);
    assert_eq!(stdout(&o), plain, "the starting prompt is not repeated");
    assert_eq!(stderr(&o), format!("ok: {KEPT} written.\n"));
    assert_eq!(read(&p, KEPT), "An idea.\r\nété");

    let o = run(&p, &args);
    assert_eq!(status(&o), 0);
    assert_eq!(
        stderr(&o),
        format!("ok: {KEPT} already has this content.\n")
    );

    p.write("idea.md", "Another idea.");
    let o = run(&p, &args);
    assert_eq!(status(&o), 1);
    assert_eq!(stdout(&o), "");
    assert!(stderr(&o).contains("starting_prompt_exists"));
    assert_eq!(read(&p, KEPT), "An idea.\r\nété");

    let o = run(&p, &[&args[..], &["--force", "--quiet"]].concat());
    assert_eq!((status(&o), stderr(&o)), (0, String::new()));
    assert_eq!(read(&p, KEPT), "Another idea.");

    let args = ["brief", "prompt", "--starting-prompt", "-", "--force"];
    assert_eq!(status(&run_with_stdin(&p, &args, b"From stdin.")), 0);
    assert_eq!(read(&p, KEPT), "From stdin.");
}

#[test]
fn a_secret_in_the_starting_prompt_is_announced_and_never_shown() {
    let p = project();
    let secret = "hunter2hunter2";
    p.write(
        "idea.md",
        &format!("An idea.\nUse API_TOKEN={secret} for it.\n"),
    );
    let args = ["brief", "prompt", "--starting-prompt", "idea.md"];
    let o = run(&p, &args);
    assert_eq!(status(&o), 0);
    let warning = format!("warning: {KEPT}:2: secret_suspected: ");
    assert!(stderr(&o).contains(&warning), "{}", stderr(&o));
    let o_json = run(&p, &[&args[..], &["--json"]].concat());
    let j = json(&o_json);
    assert_eq!(j["data"]["warnings"][0]["line"], 2);
    assert_eq!(j["data"]["starting_prompt"], KEPT);
    for text in [stdout(&o), stderr(&o), stdout(&o_json), stderr(&o_json)] {
        assert!(!text.contains("hunt"), "{text}");
    }
}

#[test]
fn a_bad_starting_prompt_is_refused() {
    let p = project();
    let args = ["brief", "prompt", "--starting-prompt", "-"];
    for bad in [
        &b" \n"[..],
        b"\xff",
        &[b'a'; 64 * 1024 + 1],
        &[b'a'; 1 << 20],
    ] {
        let o = run_with_stdin(&p, &args, bad);
        assert_eq!(status(&o), 1);
        assert_eq!(stdout(&o), "");
        assert!(stderr(&o).contains("starting_prompt_invalid"));
        assert!(!exists(&p, KEPT));
    }
}

// brief import

#[test]
fn a_valid_answer_becomes_the_definition() {
    let p = project();
    let o = import(&p, ANSWER, &[]);
    assert_eq!((status(&o), stdout(&o)), (0, String::new()));
    assert_eq!(stderr(&o), format!("ok: {DEFINITION} written.\n"));
    assert_eq!(read(&p, DEFINITION), DEFINITION_TEXT);

    let p = project();
    let o = run_with_stdin(&p, &["brief", "import", "-"], ANSWER.as_bytes());
    assert_eq!((status(&o), stdout(&o)), (0, String::new()));
    assert_eq!(stderr(&o), format!("ok: {DEFINITION} written.\n"));
    assert_eq!(read(&p, DEFINITION), DEFINITION_TEXT);
}

#[test]
fn check_accepts_the_result() {
    let p = Project::new();
    p.write(DEFINITION, "old");
    assert_eq!(status(&import(&p, ANSWER, &["--force"])), 0);
    let o = run(&p, &["check"]);
    assert_eq!(status(&o), 0, "{}", stderr(&o));
}

#[test]
fn what_is_left_to_a_person_is_listed_and_is_not_a_failure() {
    let p = project();
    p.write(".spillway/project.json", "{}");
    let answer = r#"{"schema_version": 1, "project": {"name": "demo-lib"},
        "languages": "to-be-decided",
        "workspace": {"up": [".spillway/up.sh"]},
        "runs": {"env": {"API_TOKEN": "hunter2"}},
        "open_questions": [{"field": "/languages", "question": "Which language?"}]}"#;
    let o = import(&p, answer, &[]);
    assert_eq!(status(&o), 0);
    let err = stderr(&o);
    for part in [
        "to complete: .spillway/project.json: definition_ambiguous: ",
        "to complete: .spillway/project.toml:2:/languages: definition_undecided: ",
        ":/workspace/up/0: command_not_found: ",
        ":/open_questions: open_questions_pending: ",
        "warning: .spillway/project.toml:11:/runs/env/API_TOKEN: secret_suspected: ",
    ] {
        assert!(err.contains(part), "{part}: {err}");
    }
    assert!(!err.contains("error:") && !err.contains("hunter2"), "{err}");

    let j = json(&import(&p, answer, &["--json"]));
    assert_eq!(j["ok"], true);
    assert_eq!(j["data"]["path"], DEFINITION);
    assert_eq!(j["data"]["written"], false);
    assert_eq!(j["data"]["to_complete"].as_array().unwrap().len(), 4);
    assert_eq!(j["data"]["warnings"][0]["code"], "secret_suspected");
}

#[test]
fn an_invalid_answer_is_reported_and_nothing_is_written() {
    let p = project();
    let bad = ANSWER.replace("[\"C\"]", "3");
    let o = import(&p, &bad, &[]);
    assert_eq!(status(&o), 1);
    let correction = stdout(&o);
    assert!(
        correction.starts_with("Your JSON is not valid. Fix only these fields:\n- /languages: ")
    );
    assert!(
        correction.ends_with("\n\nReply with the whole corrected JSON object, and nothing else.\n")
    );
    assert_eq!(
        stderr(&o),
        "brief import failed: 1 problem in the answer. Send the correction message back to the model.\n"
    );

    let o = import(&p, &bad, &["--json"]);
    assert_eq!((status(&o), stderr(&o)), (1, String::new()));
    let error = &json(&o)["error"];
    assert_eq!(error["code"], "definition_invalid");
    assert_eq!(error["details"]["correction"], correction);
    assert_eq!(error["details"]["problems"][0]["pointer"], "/languages");
    assert!(!exists(&p, DEFINITION));
}

#[test]
fn an_existing_definition_is_only_replaced_with_force() {
    let p = project();
    let old = format!("# A decision of a person.\n{DEFINITION_TEXT}");
    p.write(DEFINITION, &old);
    let o = import(&p, ANSWER, &[]);
    assert_eq!((status(&o), stdout(&o)), (1, String::new()));
    assert!(stderr(&o).contains("definition_exists"));
    assert_eq!(read(&p, DEFINITION), old);
    let o = import(&p, ANSWER, &["--json"]);
    assert_eq!(json(&o)["error"]["code"], "definition_exists");

    assert_eq!(status(&import(&p, ANSWER, &["--force"])), 0);
    assert_eq!(read(&p, DEFINITION), DEFINITION_TEXT);
    let o = import(&p, ANSWER, &[]);
    assert_eq!((status(&o), stdout(&o)), (0, String::new()));
    assert_eq!(
        stderr(&o),
        format!("ok: {DEFINITION} already has this content.\n")
    );
    let files = fs::read_dir(p.root().join(".spillway")).unwrap().count();
    assert_eq!(files, 2, "no temporary file is left");
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_is_never_written_through() {
    let p = project();
    let outside = p.dir.path().join("outside");
    fs::write(&outside, "mine").unwrap();
    for path in [DEFINITION, KEPT] {
        std::os::unix::fs::symlink(&outside, p.root().join(path)).unwrap();
    }
    p.write("idea.md", "An idea.");
    for args in [
        &["brief", "import", "answer.json", "--force"][..],
        &["brief", "prompt", "--starting-prompt", "idea.md", "--force"],
    ] {
        p.write("answer.json", ANSWER);
        let o = run(&p, args);
        assert_eq!(status(&o), 1, "{args:?}");
        assert!(stderr(&o).contains("not a regular file"));
    }
    assert_eq!(fs::read_to_string(outside).unwrap(), "mine");
}

#[test]
fn a_hostile_answer_is_refused_quickly_and_briefly() {
    let p = project();
    let marker = "s3cr3t-value";
    let wide: Vec<String> = (0..5000).map(|i| format!("\"k{i}\":1")).collect();
    for (answer, code) in [
        ("a".repeat(5 << 20), "definition_too_large"),
        ("[".repeat(60_000), "definition_too_deep"),
        ("{\"a\":".repeat(10_000), "definition_too_deep"),
        (format!("{{{}}}", wide.join(",")), "schema_violation"),
        (format!("[\"{marker}\"]"), "schema_violation"),
        (
            ANSWER.replace("[\"C\"]", &format!("{{\"x\": \"{marker}\"}}")),
            "schema_violation",
        ),
        (
            ANSWER.replace("demo-lib", "\\u001b[31m\\u202e\\nerror: x"),
            "schema_violation",
        ),
        (format!("{marker} \x1b[31m"), "definition_parse_error"),
    ] {
        let o = import(&p, &answer, &[]);
        assert_eq!(status(&o), 1, "{code}");
        let text = stdout(&o);
        assert!(text.contains(code), "{code}: {text}");
        assert!(text.len() < 200 * 1024, "{code}: {} bytes", text.len());
        assert!(
            !text.contains(marker) && !text.contains('\u{202e}'),
            "{text}"
        );
        assert!(!exists(&p, DEFINITION));
    }
}

#[test]
fn nothing_of_the_answer_is_executed() {
    let p = project();
    let marker = p.root().join("marker");
    let touch = format!("touch {}", marker.display());
    let script = format!("#!/bin/sh\n{touch}\n");
    p.write_executable(&p.root().join("run.sh"), &script);
    let answer = serde_json::json!({
        "schema_version": 1,
        "project": {"name": "demo-lib", "description": format!("$({touch}) `{touch}`; {touch}")},
        "languages": [format!("$({touch})").chars().take(50).collect::<String>()],
        "workspace": {"up": ["touch", marker], "down": ["./run.sh"]},
        "tests": {"unit": {"tool": "sh", "command": ["sh", "-c", touch]}},
        "runs": {"prepare": ["./run.sh"], "env": {"X": format!("$({touch})")}},
    });
    let o = import(&p, &answer.to_string(), &[]);
    assert_eq!(status(&o), 0, "{}", stderr(&o));
    assert!(read(&p, DEFINITION).contains("$(touch "));
    assert!(!marker.exists());
}

// Both

#[test]
fn usage_errors_and_unreadable_files() {
    let p = project();
    for args in [
        &["brief"][..],
        &["brief", "other"],
        &["brief", "import"],
        &["brief", "import", "none.json"],
        &["brief", "import", "a", "b"],
        &["brief", "import", "a", "--rev", "HEAD"],
        &["brief", "import", "a", "--for-llm"],
        &["brief", "prompt", "a"],
        &["brief", "prompt", "--starting-prompt", "none.md"],
        &["brief-prompt"],
        &["validate", "a"],
        &["check", "--force"],
    ] {
        let o = run(&p, args);
        assert_eq!((status(&o), stdout(&o)), (2, String::new()), "{args:?}");
        assert!(stderr(&o).starts_with("error: invalid_usage: "), "{args:?}");
        let o = run(&p, &[args, &["--json"]].concat());
        assert_eq!(status(&o), 2);
        assert_eq!(json(&o)["error"]["code"], "invalid_usage");
    }
    #[cfg(unix)]
    {
        let o = run(&p, &["brief", "import", "."]);
        assert_eq!(status(&o), 4);
        assert!(stderr(&o).contains("io_error"));
    }
}

#[test]
fn a_lock_is_needed_and_its_version_decides() {
    let p = Project::bare();
    p.write("answer.json", ANSWER);
    let commands = [
        &["brief", "prompt"][..],
        &["brief", "import", "answer.json"],
    ];
    let expect = |code: &str, exit: i32| {
        for args in commands {
            let o = run(&p, args);
            assert_eq!((status(&o), stdout(&o)), (exit, String::new()), "{args:?}");
            assert!(stderr(&o).contains(code), "{}", stderr(&o));
        }
    };
    expect("lock_missing", 1);
    p.write(".spillway/lock.toml", "nonsense");
    expect("lock_invalid", 1);
    p.write(
        ".spillway/lock.toml",
        "lock_format = 99\nversion = \"9.0.0\"\n",
    );
    expect("lock_format_unsupported", 3);
    p.write(".spillway/lock.toml", &lock("99.0.0", &[]));
    expect("version_not_installed", 4);
    assert!(!exists(&p, DEFINITION));
}

#[test]
fn an_agent_the_catalogue_does_not_have_writes_nothing() {
    let p = project();
    let answer = ANSWER.replace(
        r#""schema_version""#,
        r#""agents": {"back-dev": {"enabled": true}}, "schema_version""#,
    );
    let o = import(&p, &answer, &[]);
    assert_eq!(status(&o), 1, "{}", stderr(&o));
    assert!(stdout(&o).contains("unknown_agent"), "{}", stdout(&o));
    assert!(stdout(&o).contains("dev-back"), "{}", stdout(&o));
    assert!(!exists(&p, DEFINITION));
}
