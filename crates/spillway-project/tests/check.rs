//! End-to-end tests of `spillway-project check`, on the working tree and on a commit.
#![cfg(unix)]

mod common;

use common::*;
use std::fs;

const DEFINITION: &str = ".spillway/project.toml";

/// A valid definition that refers to files, all written by `with_files`.
const WITH_FILES: &str = r#"schema_version = 1
languages = ["C"]

[project]
name = "demo-lib"

[workspace]
up = ["scripts/up.sh"]

[agents]
review-code = { enabled = true, overlay = "docs/review.md" }

[runs]
env_template = ".env.example"
"#;

fn with_files() -> Project {
    let p = Project::new();
    p.write(DEFINITION, WITH_FILES);
    p.write("scripts/up.sh", "#!/bin/sh\ntouch marker\n");
    p.write("docs/review.md", "Notes.\n");
    p.write(".env.example", "NODE_ENV=test\n");
    p.commit("files");
    p
}

/// `check` on the working tree, then on `HEAD`.
fn both(p: &Project) -> [std::process::Output; 2] {
    [p.run(&["check"]), p.run(&["check", "--rev", "HEAD"])]
}

#[test]
fn a_clean_project_passes() {
    let p = Project::new();
    let o = p.run(&["check"]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(
        stdout(&o),
        format!("ok: 15 managed files checked (spillway-project {VERSION}).\n")
    );
    assert!(p.run(&["check", "--quiet"]).stdout.is_empty());

    let o = p.run(&["check", "--json"]);
    assert!(o.stderr.is_empty());
    let v = json(&o);
    assert_eq!(v["ok"], true);
    assert_eq!(v["contract"], 1);
    assert_eq!(v["data"]["version"], VERSION);
    assert_eq!(v["data"]["managed_files"], 15);
}

#[test]
fn every_problem_is_on_stderr_sorted_by_path() {
    let p = Project::new();
    p.write(AGENT, "changed\n");
    fs::remove_file(p.root().join(HOOK)).unwrap();
    fs::remove_file(p.root().join(DEFINITION)).unwrap();
    let o = p.run(&["check"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(o.stdout.is_empty());
    let text = stderr(&o);
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(lines.len(), 4, "{text}");
    assert!(lines[0].starts_with(&format!(
        "error: {AGENT}: managed_file_modified: differs from Spillway {VERSION}."
    )));
    assert!(lines[1].starts_with(&format!("error: {HOOK}: managed_file_missing: ")));
    assert!(lines[2].starts_with("error: .spillway/project.toml: definition_missing: "));
    assert_eq!(
        lines[3],
        format!("check failed: 3 problems (spillway-project {VERSION}).")
    );

    let o = p.run(&["check", "--json"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(o.stderr.is_empty());
    let v = json(&o);
    assert_eq!(v["error"]["code"], "check_failed");
    let codes: Vec<_> = v["error"]["details"]["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        codes,
        [
            "managed_file_modified",
            "managed_file_missing",
            "definition_missing"
        ]
    );
}

#[test]
fn exit_statuses_of_the_lock_problems() {
    let p = Project::new();
    let good = lock(VERSION, &[]);
    for (text, code, status) in [
        ("<<<<<<< HEAD\n".to_string(), "lock_invalid", 1),
        (good.replace(AGENT, "../outside"), "lock_invalid", 1),
        (
            good.replace("lock_format = 1", "lock_format = 2"),
            "lock_format_unsupported",
            3,
        ),
    ] {
        p.write(".spillway/lock.toml", &text);
        let o = p.run(&["check"]);
        assert_eq!(o.status.code(), Some(status), "{}", stderr(&o));
        assert!(stderr(&o).starts_with("error: .spillway/lock.toml"));
        assert!(stderr(&o).contains(&format!(": {code}: ")));
    }
    fs::remove_file(p.root().join(".spillway/lock.toml")).unwrap();
    let o = p.run(&["check"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).starts_with("error: .spillway/lock.toml: lock_missing: "));
}

#[test]
fn crlf_checkout_passes() {
    let p = Project::new();
    p.write(AGENT, &AGENT_TEXT.replace('\n', "\r\n"));
    assert_eq!(p.run(&["check"]).status.code(), Some(0));
}

#[test]
fn rev_checks_the_commit_and_not_the_working_tree() {
    let p = Project::new();
    let good = p.git(&["rev-parse", "HEAD"]);
    p.write(AGENT, "changed\n");

    // Good commit, uncommitted drift.
    assert_eq!(p.run(&["check"]).status.code(), Some(1));
    let o = p.run(&["check", "--rev", &good]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));

    // Bad commit, uncommitted fix.
    let bad = p.commit("bad");
    p.write(AGENT, AGENT_TEXT);
    assert_eq!(p.run(&["check"]).status.code(), Some(0));
    let o = p.run(&["check", "--rev", &bad]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("managed_file_modified"));
}

#[test]
fn rev_reads_the_lock_and_the_definition_of_the_commit_too() {
    let p = Project::bare();
    p.write("README", "x");
    let before = p.commit("before Spillway");
    p.write(".spillway/lock.toml", &lock(VERSION, &[]));
    let no_definition = p.commit("lock only");
    p.write(DEFINITION, DEFINITION_TEXT);
    assert!(stderr(&p.run(&["check", "--rev", &before])).contains("lock_missing"));
    let text = stderr(&p.run(&["check", "--rev", &no_definition]));
    assert!(text.contains("definition_missing"), "{text}");
}

#[test]
fn rev_that_names_no_commit() {
    let p = Project::new();
    let o = p.run(&["check", "--rev", "no-such-branch"]);
    assert_eq!(o.status.code(), Some(2));
    // An exact commit this copy lacks is the fault of the machine, not of the project.
    let o = p.run(&["check", "--rev", &"1".repeat(40)]);
    assert_eq!(o.status.code(), Some(4));
    assert!(stderr(&o).contains("io_error"));
}

#[test]
fn a_symlink_is_not_followed_out_of_the_project() {
    let p = Project::new();
    let outside = p.dir.path().join("outside.md");
    fs::write(&outside, AGENT_TEXT).unwrap();
    let file = p.root().join(AGENT);
    fs::remove_file(&file).unwrap();
    std::os::unix::fs::symlink(&outside, &file).unwrap();
    let o = p.run(&["check"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("must be a regular file"));
}

#[test]
fn nothing_from_the_project_is_run_or_written() {
    let p = Project::new();
    p.write(
        DEFINITION,
        &format!("{DEFINITION_TEXT}\n[workspace]\nup = [\"touch\", \"marker\"]\n"),
    );
    p.commit("commands");
    // Git settings that would run a program on a status or a diff.
    let script = p.dir.path().join("spy");
    p.write_executable(&script, "#!/bin/sh\ntouch marker\n");
    let spy = script.to_str().unwrap();
    p.git(&["config", "core.fsmonitor", spy]);
    p.git(&["config", "diff.external", spy]);
    let index = fs::read(p.root().join(".git/index")).unwrap();
    for args in [&["check"][..], &["check", "--rev", "HEAD"]] {
        assert_eq!(p.run(args).status.code(), Some(0));
    }
    assert!(!p.root().join("marker").exists());
    assert_eq!(fs::read(p.root().join(".git/index")).unwrap(), index);
    assert_eq!(fs::read_dir(p.dir.path().join("cache")).unwrap().count(), 0);
}

#[test]
fn works_from_a_subfolder_and_from_elsewhere() {
    let p = Project::new();
    let sub = p.root().join(".spillway/agents");
    let o = p.command(BIN).arg("check").current_dir(&sub).output();
    assert_eq!(o.unwrap().status.code(), Some(0));

    let elsewhere = p.dir.path().join("home");
    let o = p
        .command(BIN)
        .args(["check", "--project-dir"])
        .arg(p.root())
        .current_dir(&elsewhere)
        // As inside a hook of another repository.
        .env("GIT_DIR", "/nonexistent")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));

    let o = p
        .command(BIN)
        .arg("check")
        .current_dir(&elsewhere)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("not inside a Git work tree"));
}

#[test]
fn usage_errors_exit_2() {
    let p = Project::new();
    for args in [
        &["check", "--nope"][..],
        &["check", "x"],
        &["check", "--rev"],
    ] {
        let o = p.run(args);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(o.stdout.is_empty());
        assert!(stderr(&o).starts_with("error: invalid_usage: "));
    }
    let o = p.run(&["check", "--nope", "--json"]);
    assert_eq!(o.status.code(), Some(2));
    assert_eq!(json(&o)["error"]["code"], "invalid_usage");
}

#[test]
fn no_escape_sequence_ever_even_from_a_hostile_lock() {
    let p = Project::new();
    p.write(AGENT, "changed\n");
    let hostile = lock(VERSION, &[]).replace(AGENT, "\\u001b[31mred");
    for text in [lock(VERSION, &[]), hostile] {
        p.write(".spillway/lock.toml", &text);
        for no_color in [false, true] {
            let mut c = p.command(BIN);
            c.arg("check").env("TERM", "xterm-256color");
            if no_color {
                c.env("NO_COLOR", "1");
            }
            let o = c.output().unwrap();
            assert_eq!(o.status.code(), Some(1));
            assert!(!o.stderr.contains(&0x1b) && !o.stdout.contains(&0x1b));
        }
    }
}

#[test]
fn a_hook_manager_can_call_it_as_any_command() {
    let p = Project::new();
    std::os::unix::fs::symlink(BIN, p.bin().join("spillway-project")).unwrap();
    let step = p.root().join("hooks.sh");
    p.write_executable(&step, "#!/bin/sh\nset -e\nspillway-project check\n");
    let run = || p.command(step.to_str().unwrap()).output().unwrap().status;
    assert_eq!(run().code(), Some(0));
    p.write(AGENT, "changed\n");
    assert_eq!(run().code(), Some(1));
}

#[test]
fn a_valid_definition_passes_without_a_warning() {
    for p in [Project::new(), with_files()] {
        for o in both(&p) {
            assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
            assert_eq!(stderr(&o), "");
        }
        assert!(!p.root().join("marker").exists());
    }
}

#[test]
fn an_invalid_definition_fails_with_its_line_and_pointer() {
    let p = Project::new();
    p.write(
        DEFINITION,
        &DEFINITION_TEXT.replace("\"demo-lib\"", "\"to-be-decided\"\nremote = 3"),
    );
    p.commit("invalid");
    for o in both(&p) {
        assert_eq!(o.status.code(), Some(1));
        assert!(o.stdout.is_empty());
        let text = stderr(&o);
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 3, "{text}");
        assert_eq!(
            lines[0],
            "error: .spillway/project.toml:5:/project/name: definition_undecided: still \
             \"to-be-decided\". Replace it with the decided value, or remove the optional field."
        );
        assert!(
            lines[1]
                .starts_with("error: .spillway/project.toml:6:/project/remote: schema_violation: "),
            "{text}"
        );
        assert!(lines[2].starts_with("check failed: 2 problems"));
    }
    for args in [
        &["check", "--json"][..],
        &["check", "--json", "--rev", "HEAD"],
    ] {
        let o = p.run(args);
        assert_eq!(o.status.code(), Some(1));
        let problem = &json(&o)["error"]["details"]["problems"][0];
        assert_eq!(problem["severity"], "error");
        assert_eq!(problem["code"], "definition_undecided");
        assert_eq!(problem["path"], DEFINITION);
        assert_eq!(problem["line"], 5);
        assert_eq!(problem["pointer"], "/project/name");
        assert!(problem["fix"].as_str().unwrap().starts_with("Replace it"));
    }
}

#[test]
fn definitions_refused_as_a_whole() {
    let p = Project::new();
    let large = format!("{DEFINITION_TEXT}#{}\n", "x".repeat(64 * 1024));
    let newer = DEFINITION_TEXT.replace("schema_version = 1", "schema_version = 999");
    for (text, code, status) in [
        ("schema_version = \n", "definition_parse_error", 1),
        (&large, "definition_too_large", 1),
        (&newer, "definition_too_new", 3),
    ] {
        p.write(DEFINITION, text);
        p.commit(code);
        for o in both(&p) {
            assert_eq!(o.status.code(), Some(status), "{}", stderr(&o));
            assert!(
                stderr(&o).contains(&format!(": {code}: ")),
                "{}",
                stderr(&o)
            );
        }
    }
    fs::write(p.root().join(DEFINITION), [0xff]).unwrap();
    p.commit("not UTF-8");
    for o in both(&p) {
        assert_eq!(o.status.code(), Some(1));
        assert!(stderr(&o).contains(": definition_parse_error: "));
    }
}

#[test]
fn a_definition_must_be_a_regular_file() {
    let p = Project::new();
    p.write("elsewhere.toml", DEFINITION_TEXT);
    fs::remove_file(p.root().join(DEFINITION)).unwrap();
    std::os::unix::fs::symlink("../elsewhere.toml", p.root().join(DEFINITION)).unwrap();
    p.commit("link");
    for o in both(&p) {
        assert_eq!(o.status.code(), Some(1));
        assert!(stderr(&o).contains(": definition_invalid: must be a regular file."));
    }
}

#[test]
fn a_json_definition_is_refused() {
    let p = Project::new();
    p.write(".spillway/project.json", "{}");
    p.commit("both forms");
    for o in both(&p) {
        assert_eq!(o.status.code(), Some(1));
        let text = stderr(&o);
        assert!(
            text.starts_with("error: .spillway/project.json: definition_ambiguous: "),
            "{text}"
        );
    }
    fs::remove_file(p.root().join(DEFINITION)).unwrap();
    p.commit("JSON only");
    for o in both(&p) {
        assert_eq!(o.status.code(), Some(1));
        let text = stderr(&o);
        assert!(text.contains(": definition_missing: "), "{text}");
        assert!(text.contains("convert .spillway/project.json"), "{text}");
    }
}

#[test]
fn rev_reads_the_committed_definition_only() {
    let p = Project::new();
    let good = p.git(&["rev-parse", "HEAD"]);

    // Valid commit, invalid working tree.
    p.write(DEFINITION, "schema_version = 1\n");
    assert_eq!(p.run(&["check"]).status.code(), Some(1));
    let o = p.run(&["check", "--rev", &good]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));

    // Invalid commit, valid working tree.
    let bad = p.commit("invalid");
    p.write(DEFINITION, DEFINITION_TEXT);
    assert_eq!(p.run(&["check"]).status.code(), Some(0));
    let o = p.run(&["check", "--rev", &bad]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains(": schema_violation: "));
}

#[test]
fn rev_looks_for_the_files_of_the_definition_in_the_commit() {
    let p = with_files();
    let good = p.git(&["rev-parse", "HEAD"]);
    let files = ["scripts/up.sh", "docs/review.md", ".env.example"];
    let kept = files.map(|f| fs::read_to_string(p.root().join(f)).unwrap());

    // In the commit, not on disk.
    for f in files {
        fs::remove_file(p.root().join(f)).unwrap();
    }
    assert_eq!(p.run(&["check"]).status.code(), Some(1));
    let o = p.run(&["check", "--rev", &good]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));

    // On disk and staged, not in the commit.
    let bad = p.commit("without the files");
    for (f, text) in files.iter().zip(&kept) {
        p.write(f, text);
    }
    p.git(&["add", "-A"]);
    assert_eq!(p.run(&["check"]).status.code(), Some(0));
    let o = p.run(&["check", "--rev", &bad]);
    assert_eq!(o.status.code(), Some(1));
    let text = stderr(&o);
    for place in [
        "8:/workspace/up/0: command_not_found: ",
        "11:/agents/review-code/overlay: file_not_found: ",
        "14:/runs/env_template: file_not_found: ",
    ] {
        assert!(
            text.contains(&format!("error: {DEFINITION}:{place}")),
            "{text}"
        );
    }
}

#[test]
fn a_suspected_secret_in_the_committed_template_is_a_warning() {
    let p = with_files();
    p.write(".env.example", "NODE_ENV=test\nDB_PASSWORD=changeme\n");
    p.commit("secret");
    for o in both(&p) {
        assert_eq!(o.status.code(), Some(0));
        let text = stderr(&o);
        assert!(
            text.starts_with("warning: .env.example:2:/runs/env_template: secret_suspected: "),
            "{text}"
        );
        assert!(!text.contains("changeme"));
    }
}

#[test]
fn a_file_of_the_commit_that_git_cannot_read_is_the_fault_of_the_machine() {
    let p = with_files();
    let id = p.git(&["rev-parse", "HEAD:.env.example"]);
    let object = format!(".git/objects/{}/{}", &id[..2], &id[2..]);
    fs::remove_file(p.root().join(object)).unwrap();
    let o = p.run(&["check", "--rev", "HEAD"]);
    assert_eq!(o.status.code(), Some(4), "{}", stderr(&o));
    assert!(stderr(&o).contains(": io_error: "));
}

#[test]
fn an_unreadable_definition_is_the_fault_of_the_machine() {
    use std::os::unix::fs::PermissionsExt;
    let p = Project::new();
    let file = p.root().join(DEFINITION);
    fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&file).is_ok() {
        return; // Root reads everything.
    }
    let o = p.run(&["check"]);
    assert_eq!(o.status.code(), Some(4), "{}", stderr(&o));
    assert!(stderr(&o).starts_with("error: .spillway/project.toml: io_error: "));
}

#[test]
fn a_lock_that_does_not_list_the_set_of_its_version_is_a_mismatch() {
    let p = Project::new();
    // Taking the hook out of the lock must not take it out of the check.
    let text = lock(VERSION, &[]);
    let from = text
        .find(&format!("\n[[managed_files]]\npath = \"{HOOK}\""))
        .unwrap();
    let to = from + text[from + 1..].find("\n[[managed_files]]").unwrap() + 1;
    let mut edited = text.clone();
    edited.replace_range(from..to, "");
    p.write(".spillway/lock.toml", &edited);
    let o = p.run(&["check"]);
    assert_eq!(o.status.code(), Some(1));
    let text = stderr(&o);
    assert!(
        text.contains(&format!("error: {HOOK}: lock_mismatch: ")),
        "{text}"
    );
}
