//! The GitHub releases of Spillway: the only place a binary is downloaded from, and how.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{self, Write};
use std::process::{Command, Stdio};

use minisign_verify::{PublicKey, Signature};

/// Compiled in: nothing a project or an environment says can change it.
pub const DOWNLOADS: &str = "https://github.com/julien-Lachaux/Spillway/releases/download";

/// The target whose assets carry no suffix: what the release job publishes today.
pub const UNSUFFIXED_TARGET: &str = "x86_64-unknown-linux-gnu";

/// Where root puts the public half of the release key, from `/`. No key is compiled in.
pub const KEY_FILE: &str = "etc/spillway/release.pub";

/// Largest release key file read.
pub const MAX_KEY: u64 = 4096;

/// The public half of the release key, as the machine gives it.
pub struct ReleaseKey(PublicKey);

impl ReleaseKey {
    /// The content of a `.pub` file of minisign.
    pub fn decode(text: &str) -> Option<Self> {
        PublicKey::decode(text).ok().map(Self)
    }

    /// The signature covers the checksums and, in its trusted comment, the version: a signed list
    /// of an older release cannot be served under a newer number.
    pub fn verify(&self, sums: &str, signature: &str, version: &str) -> Result<(), String> {
        let bad = |_| "the signature of the release does not match the release key".to_string();
        let signature = Signature::decode(signature).map_err(bad)?;
        self.0
            .verify(sums.as_bytes(), &signature, false)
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
}

/// Variables of the caller that a download keeps when the rest is cleared.
const PROXY_VARIABLES: [&str; 6] = [
    "HTTPS_PROXY",
    "https_proxy",
    "NO_PROXY",
    "no_proxy",
    "ALL_PROXY",
    "all_proxy",
];

pub trait Http {
    /// Write the body found at `url` to `out`. Anything but a success is an error.
    fn get(&self, url: &str, out: &mut dyn Write) -> io::Result<()>;
}

/// The system's `curl`: it brings TLS, the system certificates and `HTTPS_PROXY`.
pub struct Curl {
    pub program: OsString,
    pub user_agent: &'static str,
    /// Give `curl` the proxy variables only, not the rest of the caller's environment.
    pub clean_env: bool,
}

impl Http for Curl {
    fn get(&self, url: &str, out: &mut dyn Write) -> io::Result<()> {
        let mut command = Command::new(&self.program);
        if self.clean_env {
            command.env_clear().envs(
                PROXY_VARIABLES
                    .iter()
                    .filter_map(|name| Some((*name, std::env::var_os(name)?))),
            );
        }
        let mut child = command
            // `-q` first: a `.curlrc` must not change what is fetched or how.
            .args(["-q", "--fail", "--silent", "--show-error", "--location"])
            .args(["--proto", "=https", "--proto-redir", "=https"])
            .args(["--connect-timeout", "20", "--max-time", "600"])
            .args(["--user-agent", self.user_agent, "--url", url])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| io::Error::other(format!("cannot run curl: {e}")))?;
        let mut stdout = child.stdout.take().expect("stdout is piped");
        if let Err(e) = io::copy(&mut stdout, out) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
        let o = child.wait_with_output()?;
        if o.status.success() {
            return Ok(());
        }
        let why = String::from_utf8_lossy(&o.stderr);
        let why = why.trim().to_string();
        // Exit 22 is an HTTP error (`--fail`): a file that does not exist is told apart.
        if o.status.code() == Some(22) && why.ends_with("404") {
            return Err(io::Error::new(io::ErrorKind::NotFound, why));
        }
        Err(io::Error::other(why))
    }
}

/// The name of the release asset of `binary` for `target`.
pub fn asset_name(binary: &str, target: &str) -> String {
    match target {
        UNSUFFIXED_TARGET => binary.into(),
        t if t.contains("windows") => format!("{binary}-{t}.exe"),
        t => format!("{binary}-{t}"),
    }
}

/// The SHA-256 per asset of a `checksums.txt`, in `sha256sum` format. `None` when a line is not
/// that, or an asset is listed twice.
pub fn checksums(text: &str) -> Option<BTreeMap<String, String>> {
    let mut sums = BTreeMap::new();
    for line in text.lines().filter(|l| !l.is_empty()) {
        // The hash, then the name, with ` *` or two spaces between.
        let (sum, name) = line.split_once(' ')?;
        let name = name.trim_start_matches([' ', '*']);
        let hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
        let valid = sum.len() == 64 && sum.bytes().all(hex) && !name.is_empty();
        if !valid || sums.insert(name.to_string(), sum.to_string()).is_some() {
            return None;
        }
    }
    Some(sums)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assets_are_suffixed_except_on_the_published_target() {
        assert_eq!(
            asset_name("spillway-env", UNSUFFIXED_TARGET),
            "spillway-env"
        );
        assert_eq!(
            asset_name("spillway", "aarch64-unknown-linux-gnu"),
            "spillway-aarch64-unknown-linux-gnu"
        );
        assert!(asset_name("spillway", "x86_64-pc-windows-msvc").ends_with(".exe"));
    }

    #[test]
    fn the_signature_must_be_of_this_key_and_this_version() {
        use minisign::{KeyAlgorithm, KeyPair};
        // Throwaway keys, kept in memory only.
        let pair = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let other = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let public = |p: &KeyPair| {
            ReleaseKey::decode(&p.pk.clone().to_box().unwrap().into_string()).unwrap()
        };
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
        assert_eq!(public(&pair).verify(sums, &signature, "1.2.3"), Ok(()));
        assert!(public(&other).verify(sums, &signature, "1.2.3").is_err());
        assert!(public(&pair)
            .verify("changed", &signature, "1.2.3")
            .is_err());
        assert!(public(&pair).verify(sums, &signature, "1.2.4").is_err());
        assert!(public(&pair)
            .verify(sums, "not a signature", "1.2.3")
            .is_err());
        assert!(ReleaseKey::decode("not a key").is_none());
    }

    #[test]
    fn checksum_files_are_read_strictly() {
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        let sums = checksums(&format!("{a}  spillway\n{b} *spillway-env\n")).unwrap();
        assert_eq!(sums["spillway"], a);
        assert_eq!(sums["spillway-env"], b);
        for bad in [
            "abc  spillway\n".to_string(),
            format!("{a}\n"),
            format!("{}  spillway\n", "A".repeat(64)),
            format!("{a}  spillway\n{b}  spillway\n"),
        ] {
            assert_eq!(checksums(&bad), None, "{bad}");
        }
    }
}
