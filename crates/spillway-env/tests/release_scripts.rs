//! The scripts of the release flow (`scripts/release/`), on a throwaway repository with a fake
//! `gh` that keeps the release in a folder. `minisign` is a fake too, except in the last test,
//! which needs the real one and uses a throwaway key. Nothing reaches a forge.
#![cfg(all(unix, target_os = "linux"))]

#[path = "../../spillway-common/tests/support/executable.rs"]
mod executable;

use executable::write_executable;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use spillway_common::release::{asset_name, checksums, UNSUFFIXED_TARGET};
use tempfile::TempDir;

const BINARIES: [&str; 5] = [
    "spillway",
    "spillway-env",
    "spillway-orchestrator",
    "spillway-project",
    "spillway-log",
];
const WINDOWS_TARGETS: [&str; 2] = ["x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc"];
const TAG: &str = "v1.2.3";

/// The assets that the release job does not build itself, named as the binaries ask for them.
fn native() -> Vec<String> {
    let arm64 = BINARIES.map(|name| asset_name(name, "aarch64-unknown-linux-gnu"));
    let windows = WINDOWS_TARGETS.iter().flat_map(|target| {
        ["spillway", "spillway-project", "spillway-desktop"].map(|name| asset_name(name, target))
    });
    let desktop = [UNSUFFIXED_TARGET, "aarch64-unknown-linux-gnu"]
        .map(|target| asset_name("spillway-desktop", target));
    arm64.into_iter().chain(windows).chain(desktop).collect()
}

const GH: &str = r#"set -eu
if [ "$1 $2" = "repo view" ]; then echo jane/spillway; exit; fi
# The real one needs a clone or GH_REPO.
if [ -z "${GH_REPO:-}" ] && ! git rev-parse --git-dir >/dev/null 2>&1; then
  echo "not a git repository" >&2; exit 1
fi
[ "$1" = release ] || exit 9
verb=$2 tag=$3
release="$FAKE_RELEASES/$tag"
shift 3
case $verb in
view)
  [ -d "$release" ] || exit 1
  if [ $# -gt 0 ]; then cat "$release.draft"; fi ;;
create)
  mkdir "$release"
  echo "$*" >"$release.args"
  echo true >"$release.draft"
  previous=
  for a in "$@"; do
    if [ -f "$a" ] && [ "$previous" != --notes-file ]; then cp "$a" "$release/"; fi
    previous=$a
  done ;;
download) cp "$release"/* "$2/" ;;
upload) cp "$1" "$release/" ;;
edit)
  [ "$*" = --draft=false ] || exit 9
  echo false >"$release.draft" ;;
*) exit 9 ;;
esac
"#;

/// Signs nothing: it records its arguments and writes a placeholder, to the file of `-x` or, as
/// minisign 2 does with an SLH-DSA key, to a name that no release has.
const MINISIGN: &str = r#"set -eu
echo "$*" >>"$FAKE_RELEASES/minisign.log"
mode=$1 signature=checksums.txt.minisig2
while [ $# -gt 0 ]; do
  if [ "$1" = -x ]; then signature=$2; fi
  shift
done
case $mode in
-S) echo fake >"$signature" ;;
-V) [ -f "$signature" ] || exit 1
  echo "spillway v1.2.3"
  exit "${FAKE_VERIFY:-0}" ;;
esac
"#;

struct Forge {
    dir: TempDir,
}

impl Forge {
    /// An `origin` with `main` and a tag on it, a clone of it, and the fake tools.
    fn new() -> Self {
        let f = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        for folder in ["releases", "bin", "origin", "dist"] {
            fs::create_dir(f.path(folder)).unwrap();
        }
        write_executable(&f.path("bin/gh"), &format!("#!/bin/sh\n{GH}"));
        f.git("origin", &["init", "--quiet", "--initial-branch=main"]);
        fs::write(f.path("notes.md"), "What is new").unwrap();
        fs::create_dir_all(f.path("origin/docs/release-notes")).unwrap();
        fs::write(f.notes(TAG), "What is new").unwrap();
        f.git("origin", &["add", "docs"]);
        f.commit("first");
        f.git("origin", &["tag", TAG]);
        f.git(".", &["clone", "--quiet", "origin", "clone"]);
        fs::write(f.path("secret.key"), "not a key").unwrap();
        fs::write(f.path("public.pub"), "not a key").unwrap();
        f
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn notes(&self, tag: &str) -> PathBuf {
        self.path(&format!("origin/docs/release-notes/{tag}.md"))
    }

    fn command(&self, program: &str, cwd: &str) -> Command {
        let mut command = Command::new(program);
        command
            .current_dir(self.path(cwd))
            .env_clear()
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.path("bin").display()),
            )
            .env("HOME", self.dir.path())
            .env("TMPDIR", self.dir.path())
            .env("FAKE_RELEASES", self.path("releases"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "Jane Doe")
            .env("GIT_AUTHOR_EMAIL", "jane@example.com")
            .env("GIT_COMMITTER_NAME", "Jane Doe")
            .env("GIT_COMMITTER_EMAIL", "jane@example.com");
        command
    }

    fn git(&self, cwd: &str, args: &[&str]) {
        let status = self.command("git", cwd).args(args).status().unwrap();
        assert!(status.success(), "git {args:?}");
    }

    fn commit(&self, message: &str) {
        self.git(
            "origin",
            &["commit", "--quiet", "--allow-empty", "-m", message],
        );
    }

    fn script(&self, name: &str, cwd: &str, args: &[&str], input: &str) -> Output {
        let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../scripts/release")
            .join(name);
        let mut command = self.command("bash", cwd);
        if name == "draft.sh" {
            command.env("GH_REPO", "jane/spillway"); // as the workflow does
        }
        let mut child = command
            .arg(script)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // A script that stops before reading closes the pipe.
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        child.wait_with_output().unwrap()
    }

    /// Built binaries answering `version`, and the files of the other systems, which nothing runs.
    fn build(&self, version: &str) {
        for name in BINARIES {
            write_executable(
                &self.path(&format!("dist/{name}")),
                &format!("#!/bin/sh\necho '{name} {version}'\n"),
            );
        }
        for name in native() {
            fs::write(self.path(&format!("dist/{name}")), &name).unwrap();
        }
    }

    /// Build and draft the release of `TAG`, as CI does.
    fn draft(&self) {
        self.build("1.2.3");
        ok(&self.script("checksums.sh", ".", &[TAG, "dist"], ""));
        ok(&self.script("draft.sh", ".", &[TAG, "dist", "notes.md"], ""));
    }

    fn sign(&self, input: &str) -> Output {
        let (key, public) = (self.path("secret.key"), self.path("public.pub"));
        let args = [TAG, key.to_str().unwrap(), public.to_str().unwrap()];
        self.script("sign.sh", "clone", &args, input)
    }

    fn publish(&self) -> Output {
        let public = self.path("public.pub");
        self.script("publish.sh", "clone", &[TAG, public.to_str().unwrap()], "")
    }

    fn published(&self) -> bool {
        fs::read_to_string(self.path("releases/v1.2.3.draft")).unwrap() == "false\n"
    }

    fn signed(&self) -> bool {
        self.path("releases/v1.2.3/checksums.txt.minisig").exists()
    }
}

fn ok(output: &Output) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
}

fn refused(output: &Output, why: &str) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "accepted");
    assert!(stderr.contains(why), "{stderr}");
}

#[test]
fn a_tag_must_be_a_version_on_main() {
    let f = Forge::new();
    let check = |tag: &str| f.script("check-tag.sh", "origin", &[tag, "refs/heads/main"], "");
    ok(&check(TAG));
    // Still on main once main has moved on.
    f.commit("second");
    ok(&check(TAG));
    f.git("origin", &["tag", "v1.2.4"]);
    refused(&check("v1.2.4"), "no docs/release-notes/v1.2.4.md");

    f.git("origin", &["switch", "--quiet", "-c", "side"]);
    f.commit("aside");
    f.git("origin", &["tag", "-a", "v2.0.0", "-m", "annotated"]);
    refused(&check("v2.0.0"), "not on main");
    for tag in ["v1", "v1.2.3.4", "v01.2.3", "vx", "1.2.3"] {
        refused(&check(tag), "not a release tag");
    }
    refused(&check("v9.9.9"), "no tag");
    let elsewhere = f.script("check-tag.sh", "origin", &[TAG, "refs/heads/none"], "");
    refused(&elsewhere, "no refs/heads/none");
}

#[test]
fn the_checksum_file_is_the_one_the_binaries_read() {
    let f = Forge::new();
    f.build("1.2.3");
    ok(&f.script("checksums.sh", ".", &[TAG, "dist"], ""));
    let text = fs::read_to_string(f.path("dist/checksums.txt")).unwrap();
    let sums = checksums(&text).unwrap();
    let native = native();
    assert_eq!(sums.len(), BINARIES.len() + native.len());
    // The Linux binaries keep the names that `install` and `self-update` ask for.
    assert!(BINARIES
        .iter()
        .all(|b| sums.contains_key(&asset_name(b, UNSUFFIXED_TARGET))));
    assert!(native.iter().all(|d| sums.contains_key(d)));

    // A release is not listed without one of the files of the other systems.
    fs::remove_file(f.path(&format!("dist/{}", native[1]))).unwrap();
    refused(
        &f.script("checksums.sh", ".", &[TAG, "dist"], ""),
        &native[1],
    );

    f.build("1.2.2");
    let wrong = f.script("checksums.sh", ".", &[TAG, "dist"], "");
    refused(&wrong, "set the workspace version");
}

/// The environments run Debian 13: a binary built on a newer system would not start there.
#[test]
fn a_binary_that_needs_a_newer_glibc_than_debian_13_is_refused() {
    let f = Forge::new();
    let check = |tag: &str| {
        f.script(
            "check-binaries.sh",
            ".",
            &[tag, env!("CARGO_BIN_EXE_spillway-env")],
            "",
        )
    };
    let tag = format!("v{}", spillway_common::version());
    let objdump = |lines: &str| {
        write_executable(
            &f.path("bin/objdump"),
            &format!("#!/bin/sh\nprintf '{lines}'\n"),
        );
    };
    objdump("0 DF *UND* (GLIBC_2.41) a\\n0 DF *UND* (GLIBC_2.9) b\\n");
    ok(&check(&tag));
    refused(&check("v99.0.0"), "set the workspace version");
    objdump("0 DF *UND* (GLIBC_2.9) a\\n0 DF *UND* (GLIBC_2.43) b\\n");
    refused(&check(&tag), "needs glibc 2.43");
    // The desktop application is not started, but its glibc is checked.
    fs::write(f.path("bin/spillway-desktop"), "\x7fELF").unwrap();
    let desktop = f.path("bin/spillway-desktop");
    let output = f.script(
        "check-binaries.sh",
        ".",
        &[&tag, desktop.to_str().unwrap()],
        "",
    );
    refused(&output, "spillway-desktop needs glibc 2.43");
    objdump("");
    refused(&check(&tag), "names no version");
}

#[test]
fn a_draft_is_created_once() {
    let f = Forge::new();
    f.draft();
    let args = fs::read_to_string(f.path("releases/v1.2.3.args")).unwrap();
    assert!(args.contains("--draft --verify-tag"), "{args}");
    assert!(!args.contains("--prerelease"), "{args}");
    assert!(args.contains("/notes.md"), "{args}");
    for name in native() {
        assert!(
            f.path(&format!("releases/v1.2.3/{name}")).exists(),
            "{name}"
        );
    }
    let again = f.script("draft.sh", ".", &[TAG, "dist", "notes.md"], "");
    refused(&again, "already exists");

    let silent = f.script("draft.sh", ".", &["v1.3.0-rc.1", "dist", "none.md"], "");
    refused(&silent, "no release notes");
    let silent = f.script("draft.sh", ".", &["v1.3.0-rc.1", "dist", "none.md"], "");
    refused(&silent, "no release notes");
    ok(&f.script("draft.sh", ".", &["v1.3.0-rc.1", "dist", "notes.md"], ""));
    let args = fs::read_to_string(f.path("releases/v1.3.0-rc.1.args")).unwrap();
    assert!(args.contains("--prerelease"), "{args}");
}

#[test]
fn the_operator_signs_the_draft_after_confirming() {
    let f = Forge::new();
    write_executable(&f.path("bin/minisign"), &format!("#!/bin/sh\n{MINISIGN}"));
    f.draft();

    refused(&f.sign("yes\n"), "not signed");
    refused(&f.sign(""), "not signed");
    assert!(!f.signed());

    let done = f.sign("v1.2.3\n");
    ok(&done);
    assert!(f.signed());
    let printed = String::from_utf8_lossy(&done.stdout);
    assert!(printed.contains("publish.sh v1.2.3 "));
    let calls = fs::read_to_string(f.path("releases/minisign.log")).unwrap();
    assert!(calls.contains("-S -H -s "), "{calls}");
    assert!(calls.contains("-t spillway v1.2.3"), "{calls}");
    // A second run signs again, over the earlier signature.
    ok(&f.sign("v1.2.3\n"));
}

#[test]
fn nothing_is_uploaded_when_something_is_wrong() {
    let f = Forge::new();
    write_executable(&f.path("bin/minisign"), &format!("#!/bin/sh\n{MINISIGN}"));
    f.draft();
    let confirm = "v1.2.3\n";

    fs::write(f.path("releases/v1.2.3/spillway-env"), "replaced").unwrap();
    refused(&f.sign(confirm), "");
    fs::copy(
        f.path("dist/spillway-env"),
        f.path("releases/v1.2.3/spillway-env"),
    )
    .unwrap();

    let executable = format!("releases/v1.2.3/{}", native()[0]);
    fs::write(f.path(&executable), "replaced").unwrap();
    refused(&f.sign(confirm), "");
    fs::remove_file(f.path(&executable)).unwrap();
    refused(&f.sign(confirm), "exactly the files of a release");
    fs::copy(
        f.path(&format!("dist/{}", native()[0])),
        f.path(&executable),
    )
    .unwrap();

    fs::write(f.path("releases/v1.2.3/extra"), "added").unwrap();
    refused(&f.sign(confirm), "exactly the files of a release");
    fs::remove_file(f.path("releases/v1.2.3/extra")).unwrap();

    fs::write(f.path("releases/v1.2.3.draft"), "false\n").unwrap();
    refused(&f.sign(confirm), "not a draft");
    fs::write(f.path("releases/v1.2.3.draft"), "true\n").unwrap();

    // The tag moved, on the forge, to a commit that is not on main.
    f.git("origin", &["switch", "--quiet", "-c", "side"]);
    f.commit("aside");
    f.git("origin", &["tag", "-f", TAG]);
    refused(&f.sign(confirm), "not on main");
    assert!(!f.signed());
}

#[test]
fn a_signature_that_the_public_key_refuses_is_not_uploaded() {
    let f = Forge::new();
    let other_key = MINISIGN.replace("${FAKE_VERIFY:-0}", "1");
    write_executable(&f.path("bin/minisign"), &format!("#!/bin/sh\n{other_key}"));
    f.draft();
    refused(&f.sign("v1.2.3\n"), "wrong key");
    assert!(!f.signed());
}

/// Nothing can be added to a published release: `publish.sh` refuses one that could not be installed.
#[test]
fn only_a_draft_with_a_valid_signature_is_published() {
    let f = Forge::new();
    let fake =
        |body: &str| write_executable(&f.path("bin/minisign"), &format!("#!/bin/sh\n{body}"));
    fake(MINISIGN);
    f.draft();
    refused(&f.publish(), "not signed");
    ok(&f.sign("v1.2.3\n"));

    fake(&MINISIGN.replace("${FAKE_VERIFY:-0}", "1"));
    refused(&f.publish(), "does not match");
    fake(&MINISIGN.replace("spillway v1.2.3", "spillway v1.2.2"));
    refused(&f.publish(), "not v1.2.3");
    fake(MINISIGN);

    let binary = f.path("releases/v1.2.3/spillway-env");
    fs::write(&binary, "replaced").unwrap();
    refused(&f.publish(), "");
    fs::remove_file(&binary).unwrap();
    refused(&f.publish(), "exactly the files of a release");
    fs::copy(f.path("dist/spillway-env"), &binary).unwrap();
    assert!(!f.published());

    ok(&f.publish());
    assert!(f.published());
    refused(&f.publish(), "not a draft");
}

/// The signature of the real `minisign` is one that `self-update` accepts. The key is of the
/// default algorithm of the installed version: SLH-DSA since minisign 2, Ed25519 before.
#[test]
fn a_real_signature_is_prehashed_and_names_the_version() {
    if !["/usr/bin/minisign", "/bin/minisign"]
        .iter()
        .any(|p| fs::metadata(p).is_ok())
    {
        eprintln!("skipped: minisign is not installed");
        return;
    }
    let f = Forge::new();
    f.draft();
    fs::remove_file(f.path("secret.key")).unwrap();
    fs::remove_file(f.path("public.pub")).unwrap();
    // Throwaway and unprotected (`-W`), so that nothing asks for a passphrase.
    let made = f
        .command("minisign", ".")
        .args(["-G", "-W", "-p", "public.pub", "-s", "secret.key"])
        .output()
        .unwrap();
    ok(&made);
    ok(&f.sign("v1.2.3\n"));

    ok(&f.publish());
    assert!(f.published());

    let read = |name: &str| fs::read_to_string(f.path(name)).unwrap();
    let key = minisign_verify::PublicKey::decode(&read("public.pub")).unwrap();
    let signature =
        minisign_verify::Signature::decode(&read("releases/v1.2.3/checksums.txt.minisig")).unwrap();
    let mut sums = read("releases/v1.2.3/checksums.txt");
    // `false`: no legacy signature, as in `self-update`.
    key.verify(sums.as_bytes(), &signature, false).unwrap();
    assert!(signature
        .trusted_comment()
        .split_whitespace()
        .any(|w| w == TAG));
    sums.push('x');
    assert!(key.verify(sums.as_bytes(), &signature, false).is_err());
}
