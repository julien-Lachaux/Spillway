//! The command flows that need another version than this one, with a fake release server.

use super::*;
use crate::release::tests::FakeHttp;
use std::fs;
use std::process::Command;

const OWN: Version = Version::new(1, 0, 0);
const BINARY: &[u8] = b"another release";

fn repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let ok = Command::new("git")
        .args(["init", "-q"])
        .arg(dir.path())
        .status()
        .unwrap();
    assert!(ok.success());
    dir
}

/// A release server whose latest version is 2.0.0, with `binary` published for target `t`.
fn server(binary: &[u8]) -> FakeHttp {
    let sum = fingerprint::of_reader(BINARY).unwrap();
    FakeHttp {
        pages: vec![
            (
                "per_page=100".into(),
                br#"[{"tag_name":"v2.0.0","draft":false,"prerelease":false}]"#.to_vec(),
            ),
            (
                "v2.0.0/checksums.txt".into(),
                format!("{sum}  spillway-project-t\n").into_bytes(),
            ),
            ("v2.0.0/spillway-project-t".into(), binary.to_vec()),
        ],
        ..Default::default()
    }
}

fn run_with(
    http: &FakeHttp,
    cache_dir: &Path,
    dispatched: bool,
    line: &[&str],
) -> Result<Outcome, Failure> {
    let cache = || Ok(Cache::new(cache_dir.to_path_buf()));
    let cx = Context {
        own: OWN,
        dispatched,
        target: "t".into(),
        cache: &cache,
        http,
        key: &|| Ok(None),
        quiet: true,
    };
    let raw: Vec<OsString> = line.iter().map(OsString::from).collect();
    let args = Args::read(&raw);
    execute(&cx, args.command.as_deref().unwrap(), &args, &raw)
}

fn code(result: Result<Outcome, Failure>) -> String {
    result.unwrap_err().remove(0).code
}

#[test]
fn latest_is_resolved_once_and_the_next_binary_gets_the_number() {
    let dir = repo();
    let p = dir.path().to_str().unwrap();
    let cache = dir.path().join("cache");
    for (line, expected) in [
        (
            vec!["init", "--version", "latest", "--project-dir", p],
            vec!["init", "--version", "2.0.0", "--project-dir", p],
        ),
        (
            vec!["init", "--version=latest", "--project-dir", p, "--future"],
            vec!["init", "--version=2.0.0", "--project-dir", p, "--future"],
        ),
    ] {
        let outcome = run_with(&server(BINARY), &cache, false, &line).unwrap();
        let Outcome::HandOver {
            binary,
            version,
            args,
        } = outcome
        else {
            panic!("not handed over");
        };
        assert_eq!(version, Version::new(2, 0, 0));
        assert_eq!(fs::read(binary).unwrap(), BINARY);
        assert_eq!(args, expected);
    }
}

#[test]
fn only_exact_versions_and_latest_are_accepted() {
    let dir = repo();
    let p = dir.path().to_str().unwrap();
    for bad in ["stable", "lts", "^1.0", "1", "v1.0.0", "Latest"] {
        let http = FakeHttp::default();
        let r = run_with(
            &http,
            dir.path(),
            false,
            &["init", "--version", bad, "--project-dir", p],
        );
        assert_eq!(code(r), "invalid_usage", "{bad}");
        assert!(http.asked.borrow().is_empty());
    }
}

#[test]
fn a_download_that_does_not_match_its_checksum_is_never_started() {
    let dir = repo();
    let p = dir.path().to_str().unwrap();
    let cache = dir.path().join("cache");
    let r = run_with(
        &server(b"tampered"),
        &cache,
        false,
        &["init", "--version", "2.0.0", "--project-dir", p],
    );
    assert_eq!(code(r), "binary_checksum_mismatch");
    assert!(!cache.join("2.0.0").exists());
    assert!(!dir.path().join(".spillway").exists());
}

#[test]
fn a_dispatched_binary_does_not_dispatch_again() {
    let dir = repo();
    let p = dir.path().to_str().unwrap();
    let http = server(BINARY);
    let r = run_with(
        &http,
        dir.path(),
        true,
        &["init", "--version", "2.0.0", "--project-dir", p],
    );
    assert_eq!(code(r), "version_not_installed");
    assert!(http.asked.borrow().is_empty());
}

#[test]
fn upgrade_hands_over_to_the_target_and_refuses_to_go_back() {
    let dir = repo();
    let p = dir.path().to_str().unwrap();
    fs::create_dir(dir.path().join(".spillway")).unwrap();
    fs::write(
        dir.path().join(LOCK),
        "lock_format = 1\nversion = \"1.5.0\"\n[checksums]\n",
    )
    .unwrap();
    let cache = dir.path().join("cache");
    let http = server(BINARY);
    let line = ["upgrade", "--to", "latest", "--project-dir", p];
    let Ok(Outcome::HandOver { args, .. }) = run_with(&http, &cache, false, &line) else {
        panic!("not handed over");
    };
    assert_eq!(args, ["upgrade", "--to", "2.0.0", "--project-dir", p]);

    let http = FakeHttp::default();
    let line = ["upgrade", "--to", "1.4.0", "--project-dir", p];
    let r = run_with(&http, &cache, false, &line);
    assert_eq!(code(r), "downgrade_refused");
    assert!(http.asked.borrow().is_empty());
}

#[test]
fn an_older_definition_without_a_migration_step_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join(".spillway")).unwrap();
    let tree = WorkTree {
        root: dir.path().to_path_buf(),
    };
    assert!(migrate(&tree).unwrap().is_none(), "no definition");
    for (text, expected) in [
        ("schema_version = 1\n", None),
        ("schema_version = 0\n", Some("definition_outdated")),
        ("schema_version = 9\n", Some("definition_too_new")),
        ("= nonsense", Some("definition_invalid")),
    ] {
        fs::write(dir.path().join(DEFINITION), text).unwrap();
        match (migrate(&tree), expected) {
            (Ok(None), None) => {}
            (Err(p), Some(code)) => assert_eq!(p[0].code, code, "{text}"),
            _ => panic!("{text}"),
        }
    }
}

#[test]
fn the_submodule_is_recognised_by_its_url() {
    for url in [
        "https://github.com/julien-Lachaux/Spillway.git",
        "git@github.com:julien-lachaux/spillway",
        "https://github.com/julien-Lachaux/Spillway/",
    ] {
        assert!(is_spillway(url), "{url}");
    }
    assert!(!is_spillway("https://github.com/someone/spillway-docs"));
}

#[test]
fn fetch_puts_the_version_a_commit_pins_in_the_cache_and_changes_nothing_else() {
    let dir = repo();
    let p = dir.path().to_str().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let sum = fingerprint::of_reader(BINARY).unwrap();
    let git = |args: &[&str]| {
        let done = Command::new("git")
            .args([
                "-C",
                p,
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.com",
            ])
            .args(args)
            .status()
            .unwrap();
        assert!(done.success(), "git {args:?}");
    };
    let lock = Lock {
        header: Header {
            version: Version::new(2, 0, 0),
            checksums: [("t".to_string(), sum)].into(),
        },
        managed_files: Vec::new(),
    };
    fs::create_dir(dir.path().join(".spillway")).unwrap();
    fs::write(dir.path().join(LOCK), lock.to_toml()).unwrap();
    git(&["add", "--all"]);
    git(&["commit", "-qm", "a"]);
    // As in the repository a publication uses: the commit, and no file.
    fs::remove_dir_all(dir.path().join(".spillway")).unwrap();
    let line = ["fetch", "--rev", "HEAD", "--project-dir", p];

    let refused = run_with(&server(b"tampered"), cache.path(), false, &line);
    assert_eq!(code(refused), "binary_checksum_mismatch");

    let http = server(BINARY);
    let Outcome::Done(done) = run_with(&http, cache.path(), false, &line).unwrap() else {
        panic!("handed over");
    };
    assert_eq!(done.data["version"], json!("2.0.0"));
    assert!(cache.path().join("2.0.0").exists());
    assert!(!dir.path().join(".spillway").exists());

    // Then without the network.
    let http = FakeHttp::default();
    run_with(&http, cache.path(), false, &line).unwrap();
    assert!(http.asked.borrow().is_empty());
}
