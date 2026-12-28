//! `spillway-env install` through the built binary. A fake `curl` serves releases from a folder:
//! nothing reaches the network, and nothing outside a temporary folder is written.
#![cfg(all(unix, debug_assertions, target_os = "linux"))]

#[path = "../../spillway-common/tests/support/executable.rs"]
mod executable;

use executable::write_executable;
use std::fs;
use std::io::Cursor;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};

use minisign::{KeyAlgorithm, KeyPair};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

use spillway_common::release::LICENCES;

const BIN: &str = env!("CARGO_BIN_EXE_spillway-env");

/// Serves `release/<version>/<asset>` and logs what was asked.
const FAKE_CURL: &str = r#"#!/bin/sh
here=${0%/*}
for url; do :; done
echo "$url" >>"$here/asked"
case "$url" in
  */download/v*) exec /bin/cat "$here/release/${url##*/download/v}" 2>/dev/null ;;
esac
exit 22
"#;

fn asset(name: &str) -> String {
    match std::env::consts::ARCH {
        "x86_64" if !cfg!(target_env = "musl") => name.into(),
        arch => {
            let libc = if cfg!(target_env = "musl") {
                "musl"
            } else {
                "gnu"
            };
            format!("{name}-{arch}-unknown-linux-{libc}")
        }
    }
}

struct Machine {
    dir: TempDir,
}

impl Machine {
    fn new() -> Self {
        let m = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        for folder in ["root", "home", "programs/release"] {
            fs::create_dir_all(m.path(folder)).unwrap();
        }
        m.executable("programs/curl", FAKE_CURL);
        m
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
    }

    fn write(&self, relative: &str, text: &str) {
        let file = self.path(relative);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn executable(&self, relative: &str, text: &str) {
        write_executable(&self.path(relative), text);
    }

    fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.path(relative)).unwrap_or_default()
    }

    /// A release whose binaries say their name and version.
    fn publish(&self, version: &str) {
        let mut sums = String::new();
        for name in [
            "spillway",
            "spillway-env",
            "spillway-orchestrator",
            "spillway-project",
            "spillway-log",
        ] {
            let text = format!("#!/bin/sh\necho '{name} {version}'\n");
            let hash: String = Sha256::digest(&text)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            sums += &format!("{hash}  {}\n", asset(name));
            self.write(
                &format!("programs/release/{version}/{}", asset(name)),
                &text,
            );
        }
        let text = format!("licences of {version}");
        let hash: String = Sha256::digest(&text)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        sums += &format!("{hash}  {LICENCES}\n");
        self.write(&format!("programs/release/{version}/{LICENCES}"), &text);
        self.write(&format!("programs/release/{version}/checksums.txt"), &sums);
    }

    fn run(&self, uid: u32, args: &str) -> Output {
        Command::new(BIN)
            .args(args.split_whitespace())
            .env_clear()
            .env("HOME", self.path("home"))
            .env("SPILLWAY_TEST_ROOT", self.path("root"))
            .env("SPILLWAY_TEST_PROGRAMS", self.path("programs"))
            .env("SPILLWAY_TEST_UID", uid.to_string())
            .output()
            .unwrap()
    }

    fn ok(&self, uid: u32, args: &str) -> Value {
        let o = self.run(uid, &format!("{args} --json"));
        let text = String::from_utf8_lossy(&o.stdout);
        assert_eq!(
            o.status.code(),
            Some(0),
            "{text}{}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_str::<Value>(&text).unwrap()["data"].clone()
    }

    /// The error code and message of a refused install.
    fn refused(&self, uid: u32, args: &str) -> (String, String) {
        let o = self.run(uid, &format!("{args} --json"));
        assert_ne!(o.status.code(), Some(0));
        let v: Value = serde_json::from_slice(&o.stdout).unwrap();
        let text = |key: &str| v["error"][key].as_str().unwrap().to_string();
        (text("code"), text("message"))
    }

    fn files(&self, relative: &str) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.path(relative)) else {
            return Vec::new();
        };
        let mut names: Vec<_> = entries
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

/// What a case does to the published release.
type Publish<'a> = &'a dyn Fn(&Machine);

/// A throwaway key, kept in memory only.
fn key_pair() -> KeyPair {
    KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap()
}

const KEY: &str = "root/etc/spillway/release.pub";

impl Machine {
    fn trust(&self, key: &KeyPair) {
        self.write(KEY, &key.pk.clone().to_box().unwrap().into_string());
    }

    /// Sign the checksums of a published release, with `signed_as` in the trusted comment.
    fn sign(&self, version: &str, key: &KeyPair, signed_as: &str) {
        let sums = self.read(&format!("programs/release/{version}/checksums.txt"));
        let comment = format!("spillway v{signed_as}");
        let signature =
            minisign::sign(None, &key.sk, Cursor::new(sums), Some(&comment), None).unwrap();
        self.write(
            &format!("programs/release/{version}/checksums.txt.minisig"),
            &signature.into_string(),
        );
    }
}

const USER: u32 = 1000;
const LOCAL_BIN: &str = "home/.local/bin";
const SYSTEM_BIN: &str = "root/usr/local/bin";

#[test]
fn a_workstation_installs_then_updates() {
    let m = Machine::new();
    m.publish("1.0.0");
    m.publish("1.1.0");
    let done = m.ok(USER, "install --version 1.0.0 --roles sensei,dev");
    assert_eq!(done["installed"].as_array().unwrap().len(), 4);
    let names = [
        "spillway",
        "spillway-env",
        "spillway-log",
        "spillway-project",
    ];
    assert_eq!(m.files(LOCAL_BIN), names);
    let mode = fs::metadata(m.path("home/.local/bin/spillway")).unwrap();
    assert_eq!(mode.permissions().mode() & 0o777, 0o755);

    // Nothing to do, nothing downloaded but the checksums.
    m.write("programs/asked", "");
    let again = m.ok(USER, "install --version 1.0.0 --roles sensei,dev");
    assert_eq!(again["installed"].as_array().unwrap().len(), 0);
    assert_eq!(m.read("programs/asked").lines().count(), 1);

    m.ok(USER, "install --version 1.1.0 --roles sensei,dev");
    assert!(m.read("home/.local/bin/spillway").contains("1.1.0"));
    assert_eq!(m.files(LOCAL_BIN), names, "no temporary file is left");

    let (code, _) = m.refused(USER, "install --version 1.0.0 --roles sensei,dev");
    assert_eq!(code, "update_refused");
    assert!(m.read("home/.local/bin/spillway").contains("1.1.0"));
}

#[test]
fn root_installs_the_declared_roles_of_a_remote_environment() {
    let m = Machine::new();
    m.publish("1.0.0");
    m.write(
        "root/etc/spillway/environment.conf",
        "SPILLWAY_ROLES=dev,orchestrator\n",
    );
    let (code, message) = m.refused(USER, "install --version 1.0.0");
    assert_eq!(code, "not_permitted", "{message}");
    let (code, _) = m.refused(0, "install --version 1.0.0 --roles sensei");
    assert_eq!(code, "invalid_request");
    m.ok(0, "install --version 1.0.0");
    assert_eq!(
        m.files(SYSTEM_BIN),
        ["spillway-env", "spillway-log", "spillway-orchestrator"]
    );
    assert!(m.files(LOCAL_BIN).is_empty());

    // A role goes away: its binary stays, and is named.
    m.write("root/etc/spillway/environment.conf", "SPILLWAY_ROLES=dev\n");
    let done = m.ok(0, "install --version 1.0.0");
    assert_eq!(done["unneeded"][0], "spillway-orchestrator");
}

const REMOTE_SETTINGS: &str = "root/etc/spillway/environment.conf";
const LOCAL_SETTINGS: &str = "home/.config/spillway/environment.conf";

#[test]
fn the_roles_of_a_first_install_are_those_of_the_environment_after_setup() {
    let m = Machine::new();
    m.publish("1.0.0");
    m.publish("1.1.0");
    m.write(REMOTE_SETTINGS, "# mine\nSPILLWAY_ENV_NAME=dev-server-1\n");
    let done = m.ok(0, "install --version 1.0.0 --roles dev,orchestrator");
    assert_eq!(done["roles_declared"], true);
    let text = "# mine\nSPILLWAY_ENV_NAME=dev-server-1\nSPILLWAY_ROLES=dev,orchestrator\n";
    assert_eq!(m.read(REMOTE_SETTINGS), text);
    let mode = fs::metadata(m.path(REMOTE_SETTINGS)).unwrap().permissions();
    assert_eq!(mode.mode() & 0o777, 0o644);

    assert_eq!(m.ok(0, "setup")["roles"], "dev,orchestrator");
    assert_eq!(m.read(REMOTE_SETTINGS), text);
    // The roles may be repeated, in any order, and are not needed any more.
    m.ok(0, "install --version 1.0.0 --roles orchestrator,dev");
    m.ok(0, "install --version 1.1.0");
    assert!(m
        .read(&format!("{SYSTEM_BIN}/spillway-orchestrator"))
        .contains("1.1.0"));
    let (code, _) = m.refused(0, "install --version 1.1.0 --roles dev");
    assert_eq!(code, "invalid_request");
    assert_eq!(m.read(REMOTE_SETTINGS), text);
}

#[test]
fn a_workstation_declares_the_roles_of_its_first_install() {
    let m = Machine::new();
    m.publish("1.0.0");
    let (_, message) = m.refused(USER, "install --version 9.9.9 --roles sensei,dev");
    assert!(message.contains("checksums"), "{message}");
    assert_eq!(m.read(LOCAL_SETTINGS), "", "a failed install declares none");

    m.ok(USER, "install --version 1.0.0 --roles sensei,dev");
    assert_eq!(m.read(LOCAL_SETTINGS), "SPILLWAY_ROLES=sensei,dev\n");
    let mode = fs::metadata(m.path(LOCAL_SETTINGS)).unwrap().permissions();
    assert_eq!(mode.mode() & 0o777, 0o600);
}

#[test]
fn root_without_a_settings_file_is_told_that_the_roles_are_not_declared() {
    let m = Machine::new();
    m.publish("1.0.0");
    let done = m.ok(0, "install --version 1.0.0 --roles dev,orchestrator");
    assert_eq!(done["roles_declared"], false);
    assert!(!m.path(REMOTE_SETTINGS).exists());
    let o = m.run(0, "install --version 1.0.0 --roles dev,orchestrator");
    let text = String::from_utf8_lossy(&o.stdout);
    assert!(text.contains("SPILLWAY_ROLES=dev,orchestrator"), "{text}");
}

#[test]
fn a_remote_environment_is_never_the_sensei() {
    let m = Machine::new();
    m.publish("1.0.0");
    m.write(REMOTE_SETTINGS, "SPILLWAY_ENV_NAME=dev-server-1\n");
    let (code, message) = m.refused(0, "install --version 1.0.0 --roles sensei,dev");
    assert_eq!(code, "invalid_request", "{message}");
    assert!(m.files(SYSTEM_BIN).is_empty());
    assert!(!m.read(REMOTE_SETTINGS).contains("ROLES"));
}

#[test]
fn a_wrong_checksum_installs_nothing_and_keeps_what_was_there() {
    let m = Machine::new();
    m.publish("1.0.0");
    m.publish("1.1.0");
    m.ok(USER, "install --version 1.0.0 --roles dev");
    // The second binary of the list is not the published one.
    m.write(
        &format!("programs/release/1.1.0/{}", asset("spillway-log")),
        "#!/bin/sh\ntouch ran\n",
    );
    let (code, message) = m.refused(USER, "install --version 1.1.0 --roles dev");
    assert_eq!(code, "runtime_error");
    assert!(
        message.contains("checksum mismatch for spillway-log"),
        "{message}"
    );
    for name in ["spillway-env", "spillway-log"] {
        assert!(m.read(&format!("{LOCAL_BIN}/{name}")).contains("1.0.0"));
    }
    assert_eq!(m.files(LOCAL_BIN), ["spillway-env", "spillway-log"]);
}

#[test]
fn the_third_party_licences_are_installed_with_the_binaries() {
    for (uid, share) in [
        (USER, "home/.local/share/doc/spillway"),
        (0, "root/usr/local/share/doc/spillway"),
    ] {
        let m = Machine::new();
        m.publish("1.0.0");
        m.publish("1.1.0");
        let file = format!("{share}/{LICENCES}");
        m.ok(uid, "install --version 1.0.0 --roles dev");
        assert_eq!(m.read(&file), "licences of 1.0.0");
        let mode = fs::metadata(m.path(&file)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o644);
        // Every account can reach it, not only the one that installs.
        let folder = fs::metadata(m.path(share)).unwrap().permissions().mode();
        assert_eq!(folder & 0o055, 0o055, "{folder:o}");
        // Missing, it comes back even when the binaries are up to date.
        fs::remove_file(m.path(&file)).unwrap();
        m.ok(uid, "install --version 1.0.0 --roles dev");
        assert_eq!(m.read(&file), "licences of 1.0.0");

        // Not the published one: nothing is installed.
        m.write(&format!("programs/release/1.1.0/{LICENCES}"), "other");
        let (code, message) = m.refused(uid, "install --version 1.1.0 --roles dev");
        assert_eq!(code, "runtime_error");
        assert!(message.contains("checksum mismatch"), "{message}");
        assert_eq!(m.read(&file), "licences of 1.0.0");
        let bin = if uid == 0 { SYSTEM_BIN } else { LOCAL_BIN };
        assert!(m.read(&format!("{bin}/spillway-env")).contains("1.0.0"));
    }
}

#[test]
fn a_binary_that_does_not_answer_as_asked_is_not_installed() {
    let m = Machine::new();
    m.publish("1.0.0");
    // The release folder of 2.0.0 holds the binaries of 1.0.0.
    for name in m.files("programs/release/1.0.0") {
        let text = m.read(&format!("programs/release/1.0.0/{name}"));
        m.write(&format!("programs/release/2.0.0/{name}"), &text);
    }
    let (_, message) = m.refused(USER, "install --version 2.0.0 --roles dev");
    assert!(message.contains("does not answer"), "{message}");
    assert!(m.files(LOCAL_BIN).is_empty());
}

#[test]
fn a_file_of_someone_else_is_neither_replaced_nor_run() {
    let m = Machine::new();
    m.publish("1.0.0");
    let ran = m.path("ran");
    let script = format!("#!/bin/sh\n: > '{}'\n", ran.display());
    m.executable(&format!("{SYSTEM_BIN}/spillway-env"), &script);
    let (code, message) = m.refused(0, "install --version 1.0.0 --roles dev");
    assert_eq!(code, "not_permitted");
    assert!(message.contains("move it away"), "{message}");
    assert_eq!(m.read(&format!("{SYSTEM_BIN}/spillway-env")), script);
    assert_eq!(m.files(SYSTEM_BIN), ["spillway-env"]);
    assert!(!ran.exists());
}

#[test]
fn what_cannot_be_installed_says_why() {
    let m = Machine::new();
    let (_, message) = m.refused(USER, "install --version 9.9.9 --roles dev");
    assert!(message.contains("checksums of Spillway 9.9.9"), "{message}");
    let (code, message) = m.refused(USER, "install --version 9.9.9");
    assert_eq!(code, "invalid_request", "{message}");
    let (code, _) = m.refused(USER, "install --version latest --roles dev");
    assert_eq!(code, "invalid_request");
    assert!(!m.read("programs/asked").contains("latest"));
}

#[test]
fn what_root_writes_during_an_install_is_closed_to_other_accounts() {
    let m = Machine::new();
    m.publish("1.0.0");
    // The fake curl notes the permissions of the files being downloaded.
    let noting = FAKE_CURL.replacen(
        "case \"$url\" in",
        "/bin/ls -l \"$here/../root/usr/local/bin\"/.*.new >>\"$here/staged\" 2>/dev/null\n\
         case \"$url\" in",
        1,
    );
    assert_ne!(noting, FAKE_CURL);
    m.executable("programs/curl", &noting);
    // A lock that another account can open is one it can hold, and no install runs any more.
    m.write("root/var/lib/spillway/install.lock", "");
    let lock = m.path("root/var/lib/spillway/install.lock");
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o644)).unwrap();

    let out = Command::new("/bin/sh")
        .args(["-c", "umask 000; exec \"$0\" \"$@\"", BIN])
        .args(["install", "--version", "1.0.0", "--roles", "dev"])
        .env_clear()
        .env("HOME", m.path("home"))
        .env("SPILLWAY_TEST_ROOT", m.path("root"))
        .env("SPILLWAY_TEST_PROGRAMS", m.path("programs"))
        .env("SPILLWAY_TEST_UID", "0")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let staged = m.read("programs/staged");
    assert!(!staged.is_empty());
    for line in staged.lines() {
        // `-rwxrwxrwx`: no write for the group (column 5) nor the others (column 8).
        assert!(&line[5..6] != "w" && &line[8..9] != "w", "{line}");
    }
    assert_eq!(fs::metadata(&lock).unwrap().permissions().mode() & 0o077, 0);
}

#[test]
fn with_a_release_key_only_a_signed_release_is_installed() {
    for uid in [USER, 0] {
        let m = Machine::new();
        let key = key_pair();
        m.trust(&key);
        m.publish("1.0.0");
        m.sign("1.0.0", &key, "1.0.0");
        let done = m.ok(uid, "install --version 1.0.0 --roles dev");
        assert_eq!(done["signature"], "verified");
        assert_eq!(done["installed"].as_array().unwrap().len(), 2);
    }
}

#[test]
fn with_a_release_key_a_missing_or_wrong_signature_installs_nothing() {
    let key = key_pair();
    let cases: [(&str, Publish); 5] = [
        ("cannot download the signature", &|_| {}),
        ("does not match the release key", &|m| {
            m.sign("1.0.0", &key_pair(), "1.0.0")
        }),
        ("does not match the release key", &|m| {
            m.sign("1.0.0", &key, "1.0.0");
            let sums = m.read("programs/release/1.0.0/checksums.txt");
            let other = format!("{sums}{}  extra\n", "0".repeat(64));
            m.write("programs/release/1.0.0/checksums.txt", &other);
        }),
        ("is not for v1.0.0", &|m| m.sign("1.0.0", &key, "0.9.0")),
        ("does not match the release key", &|m| {
            m.write("programs/release/1.0.0/checksums.txt.minisig", "junk")
        }),
    ];
    for (why, publish) in cases {
        let m = Machine::new();
        m.trust(&key);
        m.publish("1.0.0");
        publish(&m);
        let (code, message) = m.refused(USER, "install --version 1.0.0 --roles dev");
        assert_eq!(code, "runtime_error", "{message}");
        assert!(message.contains(why), "{why}: {message}");
        assert!(m.files(LOCAL_BIN).is_empty(), "{why}");
        // No binary is even downloaded.
        let asked = m.read("programs/asked");
        assert!(
            asked.lines().all(|l| l.contains("checksums.txt")),
            "{asked}"
        );
    }
}

#[test]
fn a_release_key_that_cannot_be_used_installs_nothing() {
    let m = Machine::new();
    m.publish("1.0.0");
    m.write(KEY, "not a key\n");
    let folder = m.path("root/etc/spillway/release.pub.d");
    for broken in ["content", "folder", "dangling link"] {
        if broken == "folder" {
            fs::remove_file(m.path(KEY)).unwrap();
            fs::create_dir(m.path(KEY)).unwrap();
        } else if broken == "dangling link" {
            fs::remove_dir(m.path(KEY)).unwrap();
            std::os::unix::fs::symlink(&folder, m.path(KEY)).unwrap();
        }
        let (code, message) = m.refused(USER, "install --version 1.0.0 --roles dev");
        assert_eq!(code, "not_configured", "{broken}: {message}");
        assert!(message.contains("release key"), "{message}");
    }
    assert!(m.read("programs/asked").is_empty());
}

#[test]
fn without_a_release_key_the_checksums_alone_are_checked_and_it_is_said() {
    let m = Machine::new();
    m.publish("1.0.0");
    let done = m.ok(USER, "install --version 1.0.0 --roles dev");
    assert_eq!(done["signature"], "not_checked");
    assert!(!m.read("programs/asked").contains("minisig"));
    let o = m.run(USER, "install --version 1.0.0 --roles dev");
    let text = String::from_utf8_lossy(&o.stdout);
    assert!(text.contains("signature not checked"), "{text}");
}
