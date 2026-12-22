//! The official releases, and nothing else: the address is compiled in. A release is accepted
//! when its `checksums.txt` carries a signature of the release key that names the version, and
//! each binary matches its checksum.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, Stdio};

use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde_json::Value;
use sha2::{Digest, Sha256};
use spillway_common::release::{checksums, DOWNLOADS};

use crate::machine::{read_bounded, Machine, SEARCH_PATH};

const RELEASES: &str = "https://api.github.com/repos/julien-Lachaux/Spillway/releases?per_page=100";
/// The public half of the release key, put there by root. Without it nothing is installed.
pub const KEY_FILE: &str = "etc/spillway/release.pub";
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

pub fn key(machine: &Machine) -> Result<PublicKey, String> {
    let file = machine.path(KEY_FILE);
    let missing = || format!("no usable release key in {}", file.display());
    let bytes = read_bounded(&file, 4096).map_err(|_| missing())?;
    PublicKey::decode(&String::from_utf8_lossy(&bytes)).map_err(|_| missing())
}

/// The signature covers the checksums and, in its trusted comment, the version: a signed list
/// of an older release cannot be served under a newer number.
fn verify(key: &PublicKey, sums: &str, signature: &str, version: &Version) -> Result<(), String> {
    let bad = |_| "the signature of the release does not match the release key".to_string();
    let signature = Signature::decode(signature).map_err(bad)?;
    key.verify(sums.as_bytes(), &signature, false)
        .map_err(bad)?;
    let expected = format!("v{version}");
    if !signature
        .trusted_comment()
        .split_whitespace()
        .any(|word| word == expected)
    {
        return Err(format!("the signature is not for {expected}"));
    }
    Ok(())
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
    verify(&key, &sums, &signature, version)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_signature_must_be_of_this_key_and_this_version() {
        use minisign::KeyPair;
        let pair = KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap();
        let other = KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap();
        let public = |p: &KeyPair| PublicKey::from_base64(&p.pk.to_base64()).unwrap();
        let sums = "abc  spillway-env\n";
        let signature = minisign::sign(
            None,
            &pair.sk,
            io::Cursor::new(sums),
            Some("spillway v1.2.3"),
            None,
        )
        .unwrap()
        .into_string();
        let v = Version::new(1, 2, 3);
        assert_eq!(verify(&public(&pair), sums, &signature, &v), Ok(()));
        assert!(verify(&public(&other), sums, &signature, &v).is_err());
        assert!(verify(&public(&pair), "changed", &signature, &v).is_err());
        let next = Version::new(1, 2, 4);
        assert!(verify(&public(&pair), sums, &signature, &next).is_err());
        assert!(verify(&public(&pair), sums, "not a signature", &v).is_err());
    }
}
