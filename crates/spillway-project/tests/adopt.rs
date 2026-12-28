//! End-to-end tests of `init`, `sync`, `upgrade` and `prune`. A fake `curl` serves the releases
//! from a folder: nothing reaches the network.
#![cfg(unix)]

mod common;

use common::*;
use minisign::{KeyAlgorithm, KeyPair};
use std::fs;
use std::io::Cursor;
use std::path::PathBuf;

/// Serves `release/<version>/<asset>` and `release/releases.json`, and logs what was asked.
const FAKE_CURL: &str = r#"#!/bin/sh
here=$(dirname "$0")
for url; do :; done
echo "$url" >>"$here/asked"
case "$url" in
  */releases\?*) exec cat "$here/release/releases.json" ;;
  */download/v*)
    file="$here/release/${url##*/download/v}"
    [ -f "$file" ] && exec cat "$file"
    echo "curl: (22) The requested URL returned error: 404" >&2 ;;
esac
exit 22
"#;

fn target() -> String {
    let system = if cfg!(target_os = "macos") {
        "apple-darwin"
    } else if cfg!(target_env = "musl") {
        "unknown-linux-musl"
    } else {
        "unknown-linux-gnu"
    };
    format!("{}-{system}", std::env::consts::ARCH)
}

fn asset() -> String {
    match target().as_str() {
        "x86_64-unknown-linux-gnu" => "spillway-project".into(),
        t => format!("spillway-project-{t}"),
    }
}

/// Publish `binary` as the release `version`.
fn publish(p: &Project, version: &str, binary: &str) {
    let dir = p.bin().join("release").join(version);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(asset()), binary).unwrap();
    let sums = format!("{}  {}\n", sha256(binary.as_bytes()), asset());
    fs::write(dir.join("checksums.txt"), sums).unwrap();
}

/// A repository with one commit, and a release server that has this version.
fn empty() -> Project {
    let p = Project::bare();
    p.write_executable(&p.bin().join("curl"), FAKE_CURL);
    publish(&p, VERSION, "this release");
    p.write("README.md", "hello\n");
    p.commit("start");
    p
}

fn adopted() -> Project {
    let p = empty();
    let o = p.run(&["init", "--version", VERSION]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    p.write(".spillway/project.toml", DEFINITION_TEXT);
    p.commit("adopt");
    p
}

fn asked(p: &Project) -> String {
    fs::read_to_string(p.bin().join("asked")).unwrap_or_default()
}

fn read(p: &Project, path: &str) -> String {
    fs::read_to_string(p.root().join(path)).unwrap()
}

fn cached(p: &Project, version: &str) -> PathBuf {
    p.dir
        .path()
        .join("cache/spillway/project")
        .join(version)
        .join("spillway-project")
}

#[test]
fn init_then_check_passes_offline() {
    use std::os::unix::fs::PermissionsExt;
    let p = adopted();
    for f in [AGENT, ".spillway/agent-instructions.md", HOOK, SCHEMA] {
        assert!(p.root().join(f).is_file(), "{f}");
    }
    let mode = fs::metadata(p.root().join(HOOK))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o100, 0o100);
    let installed = p.root().canonicalize().unwrap().join(".git/spillway-hooks");
    assert_eq!(
        p.git(&["config", "core.hooksPath"]),
        installed.to_str().unwrap()
    );
    assert_eq!(read(&p, ".git/spillway-hooks/pre-push"), HOOK_TEXT);
    let lock = read(&p, ".spillway/lock.toml");
    assert!(lock.contains(&format!("version = \"{VERSION}\"")), "{lock}");
    assert!(lock.contains(&sha256(b"this release")), "{lock}");
    assert!(!lock.contains("brief"), "{lock}");
    assert_eq!(fs::read(cached(&p, VERSION)).unwrap(), b"this release");

    let before = asked(&p);
    let o = p.run(&["check"]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(asked(&p), before, "check never downloads");
    assert_eq!(p.git(&["status", "--porcelain"]), "");

    let o = p.run(&["init", "--version", VERSION]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("already_initialised"));
}

#[test]
fn init_latest_records_the_exact_number_and_needs_no_prompt() {
    let p = empty();
    let list = format!(r#"[{{"tag_name":"v{VERSION}","draft":false,"prerelease":false}}]"#);
    fs::write(p.bin().join("release/releases.json"), list).unwrap();
    let o = p.run(&["init", "--version", "latest", "--json"]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    let v = json(&o);
    assert_eq!(v["data"]["version"], VERSION);
    assert!(read(&p, ".spillway/lock.toml").contains(&format!("version = \"{VERSION}\"")));
}

#[test]
fn upgrade_list_shows_the_stable_releases_and_changes_nothing() {
    let p = adopted();
    let entry = |tag: &str, pre: bool| {
        format!(r#"{{"tag_name":"{tag}","draft":false,"prerelease":{pre}}}"#)
    };
    let list = [
        entry(&format!("v{VERSION}"), false),
        entry("v99.0.0", false),
        entry("v100.0.0", true),
    ];
    fs::write(
        p.bin().join("release/releases.json"),
        format!("[{}]", list.join(",")),
    )
    .unwrap();
    let o = p.run(&["upgrade", "--list"]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(stdout(&o), format!("ok: 99.0.0\nok: {VERSION} (pinned)\n"));
    let v = json(&p.run(&["upgrade", "--list", "--json"]));
    assert_eq!(v["data"]["pinned"], VERSION);
    assert_eq!(v["data"]["versions"][0], "99.0.0");
    assert_eq!(p.git(&["status", "--porcelain"]), "");
    let o = p.run(&["upgrade", "--list", "--to", VERSION]);
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn init_lists_every_conflict_and_writes_nothing() {
    let p = empty();
    p.write(AGENT, "mine\n");
    p.write(HOOK, "mine\n");
    let o = p.run(&["init", "--version", VERSION]);
    assert_eq!(o.status.code(), Some(1));
    let text = stderr(&o);
    for f in [AGENT, HOOK] {
        assert!(text.contains(&format!("{f}: path_conflict")), "{text}");
    }
    assert!(!p.root().join(".spillway/lock.toml").exists());
    assert_eq!(read(&p, HOOK), "mine\n");
    assert_eq!(asked(&p), "");
}

#[test]
fn a_binary_of_the_cache_that_is_not_the_released_one_is_told_with_its_place() {
    let p = empty();
    let cached = p
        .dir
        .path()
        .join(format!("cache/spillway/project/{VERSION}/spillway-project"));
    fs::create_dir_all(cached.parent().unwrap()).unwrap();
    p.write_executable(&cached, "#!/bin/sh\ntouch ran\n");
    let o = p.run(&["init", "--version", VERSION, "--json"]);
    assert_eq!(o.status.code(), Some(4));
    let error = &json(&o)["error"];
    assert_eq!(error["code"], "binary_checksum_mismatch");
    let problem = &error["details"]["problems"][0];
    assert_eq!(problem["path"], cached.to_str().unwrap());
    assert!(problem["fix"].as_str().unwrap().contains("Delete it"));
    // Neither run nor replaced.
    assert!(!p.root().join("ran").exists());
    assert!(cached.exists());
}

#[test]
fn init_refuses_the_submodule_and_leaves_existing_hooks_alone() {
    let p = empty();
    p.write(
        ".gitmodules",
        "[submodule \"s\"]\n\tpath = base\n\turl = https://github.com/julien-Lachaux/Spillway.git\n",
    );
    let o = p.run(&["init", "--version", VERSION]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("base: submodule_present"));

    fs::remove_file(p.root().join(".gitmodules")).unwrap();
    p.write_executable(&p.root().join(".git/hooks/pre-commit"), "#!/bin/sh\n");
    let o = p.run(&["init", "--version", VERSION]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(stderr(&o).contains("warning: this clone already has its own hooks"));
    let config = read(&p, ".git/config");
    assert!(!config.contains("hooksPath"), "{config}");
}

#[test]
fn a_download_that_fails_leaves_the_project_untouched() {
    let p = empty();
    fs::remove_file(p.bin().join("release").join(VERSION).join(asset())).unwrap();
    let o = p.run(&["init", "--version", VERSION]);
    assert_eq!(o.status.code(), Some(4));
    assert!(stderr(&o).contains("network_error"), "{}", stderr(&o));
    assert_eq!(p.git(&["status", "--porcelain"]), "");
}

#[test]
fn sync_restores_what_was_edited_and_nothing_else() {
    let p = adopted();
    p.write(AGENT, "edited\n");
    fs::remove_file(p.root().join(SCHEMA)).unwrap();
    p.write(".claude/agents/mine.md", "mine\n");
    assert_eq!(p.run(&["check"]).status.code(), Some(1));
    let o = p.run(&["sync"]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(
        stdout(&o),
        format!("ok: restored {AGENT}\nok: restored {SCHEMA}\n")
    );
    assert_eq!(read(&p, ".claude/agents/mine.md"), "mine\n");
    assert_eq!(p.run(&["check"]).status.code(), Some(0));
    assert_eq!(stdout(&p.run(&["sync"])), "ok: nothing to restore.\n");
}

#[test]
fn sync_fixes_the_lock_but_not_over_a_file_it_does_not_list() {
    let p = adopted();
    let lock = read(&p, ".spillway/lock.toml");
    let cut = lock.find("\n[[managed_files]]").unwrap();
    p.write(".spillway/lock.toml", &lock[..cut]);
    let o = p.run(&["sync"]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(read(&p, ".spillway/lock.toml"), lock);

    p.write(".spillway/lock.toml", &lock[..cut]);
    p.write(AGENT, "now mine\n");
    let o = p.run(&["sync"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("path_conflict"));
    assert_eq!(read(&p, AGENT), "now mine\n");
}

#[test]
fn sync_hands_over_to_the_pinned_version() {
    let p = adopted();
    let fake = "#!/bin/sh\necho \"pinned $*\"\n";
    publish(&p, "99.0.0", fake);
    let text = lock("99.0.0", &[(&target(), &sha256(fake.as_bytes()))]);
    p.write(".spillway/lock.toml", &text);
    let o = p.run(&["sync"]);
    assert_eq!(stdout(&o), "pinned sync\n", "{}", stderr(&o));
}

#[test]
fn a_pinned_version_downloaded_without_a_release_key_is_said_once() {
    let fake = "#!/bin/sh\necho \"pinned $*\"\n";
    for command in ["sync", "fetch"] {
        let p = adopted();
        publish(&p, "99.0.0", fake);
        let text = lock("99.0.0", &[(&target(), &sha256(fake.as_bytes()))]);
        p.write(".spillway/lock.toml", &text);
        let o = p.run(&[command]);
        assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
        let warned = "the signature of the release is not checked";
        assert_eq!(stderr(&o).matches(warned).count(), 1, "{}", stderr(&o));
        // Nothing is downloaded any more.
        let o = p.run(&[command]);
        assert!(!stderr(&o).contains(warned), "{}", stderr(&o));
    }
}

/// A project adopted by an older version: an older hook, and a file this version drops.
fn old_project() -> Project {
    let p = empty();
    let (old_hook, gone) = ("#!/bin/sh\n", "old\n");
    p.write_executable(&p.root().join(HOOK), old_hook);
    p.write(".claude/agents/old.md", gone);
    let entry = |path: &str, content: &str, kind: &str| {
        let sum = sha256(content.as_bytes());
        format!("\n[[managed_files]]\npath = \"{path}\"\nsha256 = \"{sum}\"\nkind = \"{kind}\"\n")
    };
    p.write(
        ".spillway/lock.toml",
        &format!(
            "lock_format = 1\nversion = \"0.0.1\"\n\n[checksums]\n{}{}",
            entry(".claude/agents/old.md", gone, "agent-definition"),
            entry(HOOK, old_hook, "hook"),
        ),
    );
    p.write(".spillway/project.toml", DEFINITION_TEXT);
    p.commit("old");
    p
}

#[test]
fn upgrade_shows_what_it_changes() {
    let p = old_project();
    let o = p.run(&["upgrade", "--to", VERSION]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    let out = stdout(&o);
    for line in [
        format!("ok: 0.0.1 -> {VERSION}"),
        format!("ok: added {AGENT}"),
        format!("ok: changed {HOOK}"),
        "ok: removed .claude/agents/old.md".to_string(),
    ] {
        assert!(out.contains(&line), "{line} in {out}");
    }
    assert!(!p.root().join(".claude/agents/old.md").exists());
    assert_eq!(read(&p, HOOK), HOOK_TEXT);
    assert_eq!(p.run(&["check"]).status.code(), Some(0));
    assert_eq!(
        p.git(&["diff", "--cached", "--name-only"]),
        "",
        "nothing staged"
    );
}

#[test]
fn upgrade_moves_the_definitions_of_the_agents_and_keeps_what_is_the_projects() {
    let p = old_project();
    let (former, text) = (".claude/agents/spillway-dev-back.md", "former\n");
    let (overlay, mine) = (".spillway/overlays/dev-back.md", ".claude/agents/mine.md");
    p.write(former, text);
    p.write(overlay, "- Ours.\n");
    p.write(mine, "mine\n");
    let sum = sha256(text.as_bytes());
    let mut lock = read(&p, ".spillway/lock.toml");
    // Sorted, after `old.md`.
    let entry = format!(
        "\n[[managed_files]]\npath = \"{former}\"\nsha256 = \"{sum}\"\nkind = \"agent-definition\"\n"
    );
    let at = lock.rfind("\n[[managed_files]]").unwrap();
    lock.insert_str(at, &entry);
    p.write(".spillway/lock.toml", &lock);
    p.commit("former definitions");
    let o = p.run(&["upgrade", "--to", VERSION]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    for line in [
        format!("ok: added {AGENT}"),
        format!("ok: removed {former}"),
    ] {
        assert!(stdout(&o).contains(&line), "{line} in {}", stdout(&o));
    }
    assert!(!p.root().join(former).exists() && p.root().join(AGENT).is_file());
    assert_eq!(read(&p, overlay), "- Ours.\n");
    assert_eq!(read(&p, mine), "mine\n");
    assert_eq!(p.run(&["check"]).status.code(), Some(0));
}

#[test]
fn upgrade_fails_when_it_cannot_move_the_former_hook() {
    let p = old_project();
    p.git(&["config", "core.hooksPath", ".spillway/hooks"]);
    fs::write(p.root().join(".git/spillway-hooks"), "in the way").unwrap();
    let o = p.run(&["upgrade", "--to", VERSION]);
    assert_eq!(o.status.code(), Some(4), "{}", stderr(&o));
    assert!(stderr(&o).contains("hook_not_installed"), "{}", stderr(&o));
    assert!(stdout(&o).contains(&format!("ok: changed {HOOK}")));
    assert_eq!(read(&p, HOOK), HOOK_TEXT);

    // What the message asks for.
    fs::remove_file(p.root().join(".git/spillway-hooks")).unwrap();
    let o = p.run(&["sync"]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(p
        .git(&["config", "core.hooksPath"])
        .ends_with("spillway-hooks"));
}

#[test]
fn upgrade_refuses_drift_and_uncommitted_changes() {
    let p = old_project();
    p.write(".claude/agents/old.md", "edited\n");
    let o = p.run(&["upgrade", "--to", VERSION]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("managed_file_modified"));

    p.write(".claude/agents/old.md", "old\n");
    p.write(
        ".spillway/project.toml",
        &format!("# note\n{DEFINITION_TEXT}"),
    );
    let o = p.run(&["upgrade", "--to", VERSION]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("uncommitted_changes"), "{}", stderr(&o));
    assert!(read(&p, ".spillway/lock.toml").contains("0.0.1"));
}

#[test]
fn upgrade_does_not_delete_a_project_file_listed_by_a_forged_lock() {
    let p = old_project();
    let sum = sha256(b"hello\n");
    let forged = format!(
        "{}\n[[managed_files]]\npath = \"README.md\"\nsha256 = \"{sum}\"\nkind = \"hook\"\n",
        read(&p, ".spillway/lock.toml")
    );
    p.write(".spillway/lock.toml", &forged);
    p.commit("forged");
    let o = p.run(&["upgrade", "--to", VERSION]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("lock_mismatch"), "{}", stderr(&o));
    assert_eq!(read(&p, "README.md"), "hello\n");
}

#[test]
fn prune_keeps_this_version_and_the_pinned_one() {
    let p = adopted();
    p.write_executable(&cached(&p, "0.0.1"), "old");
    let o = p.run(&["prune"]);
    assert_eq!(stdout(&o), "ok: removed 0.0.1\n", "{}", stderr(&o));
    assert!(cached(&p, VERSION).exists());
    assert!(!cached(&p, "0.0.1").exists());
}

/// What a case does to the published release.
type Publish<'a> = &'a dyn Fn(&Project);

/// A throwaway key, kept in memory only.
fn key_pair() -> KeyPair {
    KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap()
}

/// Where the operator puts the public key, and where root does.
const USER_KEY: &str = "home/.config/spillway/release.pub";
const SYSTEM_KEY: &str = "root/etc/spillway/release.pub";

fn put(p: &Project, file: &str, text: &str) {
    let file = p.dir.path().join(file);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

fn trust(p: &Project, file: &str, key: &KeyPair) {
    put(p, file, &key.pk.clone().to_box().unwrap().into_string());
}

/// Sign the checksums of a published release, with `signed_as` in the trusted comment.
fn sign(p: &Project, version: &str, key: &KeyPair, signed_as: &str) {
    let dir = p.bin().join("release").join(version);
    let sums = fs::read(dir.join("checksums.txt")).unwrap();
    let comment = format!("spillway v{signed_as}");
    let signature = minisign::sign(None, &key.sk, Cursor::new(sums), Some(&comment), None);
    let signature = signature.unwrap().into_string();
    fs::write(dir.join("checksums.txt.minisig"), signature).unwrap();
}

fn untouched(p: &Project) {
    assert!(!p.root().join(".spillway").exists());
    assert!(!cached(p, VERSION).exists());
    assert!(
        !asked(p).lines().any(|l| l.ends_with(&asset())),
        "{}",
        asked(p)
    );
}

#[test]
fn with_a_release_key_init_takes_a_signed_release() {
    for file in [USER_KEY, SYSTEM_KEY] {
        let p = empty();
        let key = key_pair();
        trust(&p, file, &key);
        sign(&p, VERSION, &key, VERSION);
        let o = p.run(&["init", "--version", VERSION]);
        assert_eq!(o.status.code(), Some(0), "{file}: {}", stderr(&o));
        assert!(asked(&p).contains("checksums.txt.minisig"));
        // Kept for the offline starts of this version.
        let kept = cached(&p, VERSION).with_file_name("checksums.txt.minisig");
        assert!(kept.is_file(), "{file}");
        assert!(!stderr(&o).contains("not checked"), "{}", stderr(&o));
    }
}

#[test]
fn with_a_release_key_init_refuses_a_missing_or_wrong_signature() {
    let key = key_pair();
    let cases: [(&str, Publish); 3] = [
        ("the release has no signature", &|_| {}),
        ("does not match the release key", &|p| {
            sign(p, VERSION, &key_pair(), VERSION)
        }),
        ("the signature is not for", &|p| {
            sign(p, VERSION, &key, "0.0.1")
        }),
    ];
    for (why, publish) in cases {
        let p = empty();
        trust(&p, USER_KEY, &key);
        publish(&p);
        let o = p.run(&["init", "--version", VERSION]);
        assert_eq!(o.status.code(), Some(4), "{why}: {}", stderr(&o));
        assert!(stderr(&o).contains(why), "{why}: {}", stderr(&o));
        assert!(
            stderr(&o).contains("release_signature_invalid"),
            "{why}: {}",
            stderr(&o)
        );
        untouched(&p);
    }
}

#[test]
fn the_key_of_root_wins_over_the_key_of_the_operator() {
    let p = empty();
    let operator = key_pair();
    trust(&p, USER_KEY, &operator);
    trust(&p, SYSTEM_KEY, &key_pair());
    sign(&p, VERSION, &operator, VERSION);
    let o = p.run(&["init", "--version", VERSION]);
    assert_eq!(o.status.code(), Some(4), "{}", stderr(&o));
    untouched(&p);
}

#[test]
fn a_release_key_that_cannot_be_used_stops_init() {
    for file in [USER_KEY, SYSTEM_KEY] {
        let p = empty();
        put(&p, file, "not a key\n");
        sign(&p, VERSION, &key_pair(), VERSION);
        let o = p.run(&["init", "--version", VERSION]);
        assert_eq!(o.status.code(), Some(4), "{}", stderr(&o));
        assert!(stderr(&o).contains("release key"), "{}", stderr(&o));
        untouched(&p);
    }
}

#[test]
fn without_a_release_key_init_checks_the_checksums_only_and_says_so() {
    let p = empty();
    let o = p.run(&["init", "--version", VERSION]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(
        stderr(&o).contains("signature of the release is not checked"),
        "{}",
        stderr(&o)
    );
    assert!(!asked(&p).contains("minisig"));
}

#[test]
fn a_key_in_the_project_is_not_a_release_key() {
    let p = empty();
    trust(&p, "project/.spillway-release.pub", &key_pair());
    trust(&p, "project/.config/spillway/release.pub", &key_pair());
    let o = p.run(&["init", "--version", VERSION]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(stderr(&o).contains("is not checked"), "{}", stderr(&o));
}

const PINNED_ELSEWHERE: &str = "99.0.0";
const PINNED_BINARY: &str = "#!/bin/sh\necho \"pinned $*\"\n";

/// An adopted project that now pins another, published version, on a machine that has a key.
fn pinned_elsewhere(key: &KeyPair) -> Project {
    let p = adopted();
    publish(&p, PINNED_ELSEWHERE, PINNED_BINARY);
    let text = lock(
        PINNED_ELSEWHERE,
        &[(&target(), &sha256(PINNED_BINARY.as_bytes()))],
    );
    p.write(".spillway/lock.toml", &text);
    trust(&p, USER_KEY, key);
    p
}

fn refused(o: &std::process::Output, why: &str) {
    assert_eq!(o.status.code(), Some(4), "{}", stderr(o));
    assert!(
        stderr(o).contains("release_signature_invalid"),
        "{}",
        stderr(o)
    );
    assert!(stderr(o).contains(why), "{}", stderr(o));
    assert!(!stdout(o).contains("pinned"), "{}", stdout(o));
}

#[test]
fn with_a_release_key_sync_downloads_only_a_signed_release() {
    let key = key_pair();
    let p = pinned_elsewhere(&key);
    refused(&p.run(&["sync"]), "the release has no signature");
    sign(&p, PINNED_ELSEWHERE, &key_pair(), PINNED_ELSEWHERE);
    refused(&p.run(&["sync"]), "does not match the release key");
    assert!(!cached(&p, PINNED_ELSEWHERE).exists());

    sign(&p, PINNED_ELSEWHERE, &key, PINNED_ELSEWHERE);
    let o = p.run(&["sync"]);
    assert_eq!(stdout(&o), "pinned sync\n", "{}", stderr(&o));
    // Offline commands verify what was kept: nothing more is asked.
    let before = asked(&p);
    assert_eq!(stdout(&p.run(&["check"])), "pinned check\n");
    assert_eq!(asked(&p), before);
}

#[test]
fn with_a_release_key_a_cached_binary_without_a_signature_is_not_started() {
    let key = key_pair();
    let p = pinned_elsewhere(&key);
    p.write_executable(&cached(&p, PINNED_ELSEWHERE), PINNED_BINARY);
    refused(&p.run(&["check"]), "no signature is kept");
    sign(&p, PINNED_ELSEWHERE, &key, PINNED_ELSEWHERE);
    assert_eq!(stdout(&p.run(&["sync"])), "pinned sync\n");
    assert_eq!(stdout(&p.run(&["check"])), "pinned check\n");
    // Another key on the machine: what was kept no longer counts.
    trust(&p, USER_KEY, &key_pair());
    refused(&p.run(&["check"]), "does not match the release key");
}

#[test]
fn with_a_release_key_the_lock_must_pin_the_signed_binary() {
    let key = key_pair();
    let p = pinned_elsewhere(&key);
    sign(&p, PINNED_ELSEWHERE, &key, PINNED_ELSEWHERE);
    let other = lock(PINNED_ELSEWHERE, &[(&target(), &sha256(b"another"))]);
    p.write(".spillway/lock.toml", &other);
    refused(&p.run(&["sync"]), "not the binary the lock pins");
    assert!(!cached(&p, PINNED_ELSEWHERE).exists());
}

#[test]
fn prune_removes_a_version_with_its_signature() {
    let key = key_pair();
    let p = pinned_elsewhere(&key);
    sign(&p, PINNED_ELSEWHERE, &key, PINNED_ELSEWHERE);
    assert_eq!(stdout(&p.run(&["sync"])), "pinned sync\n");
    p.write(".spillway/lock.toml", &lock(VERSION, &[]));
    let o = p.run(&["prune"]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(!cached(&p, PINNED_ELSEWHERE).parent().unwrap().exists());
}
