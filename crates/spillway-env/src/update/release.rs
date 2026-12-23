//! The official releases, and nothing else: the address is compiled in. A release is accepted
//! when its `checksums.txt` carries a signature of the release key that names the version, and
//! each binary matches its checksum.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, Stdio};

use semver::Version;
use serde_json::Value;
use sha2::{Digest, Sha256};
use spillway_common::release::{checksums, ReleaseKey, DOWNLOADS, KEY_FILE, MAX_KEY};

use crate::machine::{read_bounded, Machine, SEARCH_PATH};

const RELEASES: &str = "https://api.github.com/repos/julien-Lachaux/Spillway/releases?per_page=100";
const MAX_TEXT: u64 = 8 << 20;
const MAX_BINARY: u64 = 200 << 20;

/// Download `url` to `file`, of `max` bytes at most, with the system's `curl`.
fn fetch(machine: &Machine, url: &str, file: &Path, max: u64) -> Result<(), String> {
    let program = machine.program("curl").ok_or("curl is not installed")?;
    let mut command = Command::new(program);
    command
        // `-q` first: a `.curlrc` must not change what is fetched or how.
        .args(["-q", "--fail", "--silent", "--show-error", "--location"])
        .args(["--proto", "=https", "--proto-redir", "=https"])
        .args(["--connect-timeout", "20", "--max-time", "600"])
        .args(["--max-filesize", &max.to_string()])
        .args(["--user-agent", "spillway-env"])
        .arg("--output")
        .arg(file)
        .args(["--url", url])
        .env_clear()
        .env("PATH", SEARCH_PATH)
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    if let Some(proxy) = std::env::var_os("HTTPS_PROXY") {
        command.env("HTTPS_PROXY", proxy);
    }
    let done = command
        .output()
        .map_err(|e| format!("cannot run curl: {e}"))?;
    if !done.status.success() {
        return Err(format!(
            "cannot download {url}: {}",
            String::from_utf8_lossy(&done.stderr).trim()
        ));
    }
    // `--max-filesize` only knows an announced size.
    match fs::metadata(file) {
        Ok(m) if m.len() <= max => Ok(()),
        _ => Err(format!("{url}: missing or larger than {max} bytes")),
    }
}

fn text(machine: &Machine, url: &str, file: &Path) -> Result<String, String> {
    fetch(machine, url, file, MAX_TEXT)?;
    let bytes = read_bounded(file, MAX_TEXT).map_err(|e| e.to_string())?;
    String::from_utf8(bytes).map_err(|_| format!("{url} is not text"))
}

/// The stable releases published, drafts and pre-releases left out.
pub fn versions(machine: &Machine, work: &Path) -> Result<Vec<Version>, String> {
    let list: Vec<Value> =
        serde_json::from_str(&text(machine, RELEASES, &work.join("releases.json"))?)
            .map_err(|_| "the list of releases is not understood")?;
    Ok(list
        .iter()
        .filter(|r| r["draft"] == false && r["prerelease"] == false)
        .filter_map(|r| Version::parse(r["tag_name"].as_str()?.strip_prefix('v')?).ok())
        .filter(|v| v.pre.is_empty() && v.build.is_empty())
        .collect())
}

pub fn key(machine: &Machine) -> Result<ReleaseKey, String> {
    let file = machine.path(KEY_FILE);
    let missing = || format!("no usable release key in {}", file.display());
    let bytes = read_bounded(&file, MAX_KEY).map_err(|_| missing())?;
    ReleaseKey::decode(&String::from_utf8_lossy(&bytes)).ok_or_else(missing)
}

/// The key of this machine for `install`: `None` when root put none. A file that is there and
/// cannot be used is an error, never the same as none.
pub fn configured_key(machine: &Machine) -> Result<Option<ReleaseKey>, String> {
    match fs::symlink_metadata(machine.path(KEY_FILE)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        _ => key(machine).map(Some),
    }
}

fn sha256(file: &Path) -> io::Result<String> {
    let mut source = File::open(file)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let read = source.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Download the `names` of `version` into `work`, verified. Nothing is run or installed.
pub fn download(
    machine: &Machine,
    version: &Version,
    names: &[&str],
    work: &Path,
) -> Result<(), String> {
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return Err("releases hold Linux x86_64 binaries only".into());
    }
    // Without the key of root nothing is installed.
    let key = key(machine)?;
    let base = format!("{DOWNLOADS}/v{version}");
    let sums = text(
        machine,
        &format!("{base}/checksums.txt"),
        &work.join("checksums.txt"),
    )?;
    let signature = text(
        machine,
        &format!("{base}/checksums.txt.minisig"),
        &work.join("checksums.txt.minisig"),
    )?;
    key.verify(&sums, &signature, &version.to_string())?;
    let sums = checksums(&sums).ok_or("the checksum file of the release is not valid")?;
    for name in names {
        let expected = sums
            .get(*name)
            .ok_or_else(|| format!("the release has no checksum for {name}"))?;
        let file = work.join(name);
        fetch(machine, &format!("{base}/{name}"), &file, MAX_BINARY)?;
        let actual = sha256(&file).map_err(|e| e.to_string())?;
        if actual != *expected {
            return Err(format!("the checksum of {name} is wrong"));
        }
    }
    Ok(())
}
