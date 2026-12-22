//! The GitHub releases of Spillway: the only place this binary downloads from. The HTTP client is
//! behind a trait, so that everything here is tested without a network.

use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::process::{Command, Stdio};

use semver::Version;
use serde_json::Value;

use crate::cache::ReleaseSource;
use crate::fingerprint::is_sha256;
use crate::lock::exact_version;
use crate::output::Problem;

/// Compiled in: nothing a project or an environment says can change it.
const DOWNLOADS: &str = "https://github.com/julien-Lachaux/Spillway/releases/download";
const RELEASES: &str = "https://api.github.com/repos/julien-Lachaux/Spillway/releases?per_page=100";

/// The asset without a target in its name: what the release job publishes today.
const UNSUFFIXED_TARGET: &str = "x86_64-unknown-linux-gnu";

/// Largest checksum file or release list read.
const MAX_TEXT: usize = 8 * 1024 * 1024;

pub trait Http {
    /// Write the body found at `url` to `out`. Anything but a success is an error.
    fn get(&self, url: &str, out: &mut dyn Write) -> io::Result<()>;
}

/// The system's `curl`: it brings TLS, the system certificates and `HTTPS_PROXY`.
pub struct Curl;

impl Http for Curl {
    fn get(&self, url: &str, out: &mut dyn Write) -> io::Result<()> {
        let mut child = Command::new("curl")
            // `-q` first: a `.curlrc` must not change what is fetched or how.
            .args(["-q", "--fail", "--silent", "--show-error", "--location"])
            .args(["--proto", "=https", "--proto-redir", "=https"])
            .args(["--connect-timeout", "20", "--max-time", "600"])
            .args(["--user-agent", "spillway-project", "--url", url])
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
        Err(io::Error::other(why.trim().to_string()))
    }
}

/// A buffer that refuses to grow past `MAX_TEXT`.
#[derive(Default)]
struct Bounded(Vec<u8>);

impl Write for Bounded {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.0.len() + buf.len() > MAX_TEXT {
            return Err(io::Error::other("the answer is too large"));
        }
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn network(what: &str, why: impl std::fmt::Display) -> Problem {
    Problem::error("network_error", "", format!("cannot {what}: {why}."))
        .fix("Check the version, the connection to github.com and HTTPS_PROXY.")
}

const WHAT: &str = "find the releases of Spillway";

pub struct GitHub<'a>(pub &'a dyn Http);

impl GitHub<'_> {
    fn text(&self, url: &str, what: &str) -> Result<String, Problem> {
        let mut body = Bounded::default();
        self.0.get(url, &mut body).map_err(|e| network(what, e))?;
        let mut text = String::new();
        body.0
            .as_slice()
            .read_to_string(&mut text)
            .map_err(|_| network(what, "the answer is not text"))?;
        Ok(text)
    }

    /// The newest release that is neither a draft nor a pre-release.
    pub fn latest(&self) -> Result<Version, Problem> {
        let newest = self.stable()?.into_iter().next();
        newest.ok_or_else(|| network(WHAT, "no stable release is published"))
    }

    /// The releases that are neither drafts nor pre-releases, newest first: those of the first
    /// page of the list, the 100 latest.
    pub fn stable(&self) -> Result<Vec<Version>, Problem> {
        let what = WHAT;
        let list: Vec<Value> = serde_json::from_str(&self.text(RELEASES, what)?)
            .map_err(|_| network(what, "the list of releases is not understood"))?;
        let mut versions: Vec<_> = list
            .iter()
            .filter(|r| r["draft"] == false && r["prerelease"] == false)
            .filter_map(|r| exact_version(r["tag_name"].as_str()?.strip_prefix('v')?))
            .filter(|v| v.pre.is_empty())
            .collect();
        versions.sort_by(|a, b| b.cmp(a));
        Ok(versions)
    }

    /// The SHA-256 of the binary of `version` for every target the release publishes.
    pub fn checksums(&self, version: &Version) -> Result<BTreeMap<String, String>, Problem> {
        let what = format!("download the checksums of Spillway {version}");
        let text = self.text(&format!("{DOWNLOADS}/v{version}/checksums.txt"), &what)?;
        let mut sums = BTreeMap::new();
        // `sha256sum` format: the hash, then the name, with ` *` or two spaces between.
        for line in text.lines() {
            let Some((sum, name)) = line.split_once(' ') else {
                continue;
            };
            let Some(target) = target_of(name.trim_start_matches([' ', '*'])) else {
                continue;
            };
            if !is_sha256(sum) || sums.insert(target, sum.to_string()).is_some() {
                return Err(network(&what, "the checksum file is not valid"));
            }
        }
        if sums.is_empty() {
            return Err(network(&what, "it lists no spillway-project binary"));
        }
        Ok(sums)
    }
}

/// The target of a release asset; `None` when it is not a `spillway-project` binary.
fn target_of(asset: &str) -> Option<String> {
    let rest = asset.strip_prefix("spillway-project")?;
    let rest = rest.strip_suffix(".exe").unwrap_or(rest);
    if rest.is_empty() {
        return Some(UNSUFFIXED_TARGET.into());
    }
    let target = rest.strip_prefix('-')?;
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
    (!target.is_empty() && target.bytes().all(plain)).then(|| target.to_string())
}

fn asset_of(target: &str) -> String {
    match target {
        UNSUFFIXED_TARGET => "spillway-project".into(),
        t if t.contains("windows") => format!("spillway-project-{t}.exe"),
        t => format!("spillway-project-{t}"),
    }
}

impl ReleaseSource for GitHub<'_> {
    fn binary(&self, version: &Version, target: &str, out: &mut dyn Write) -> io::Result<()> {
        let url = format!("{DOWNLOADS}/v{version}/{}", asset_of(target));
        self.0.get(&url, out)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Answers by the end of the URL, and remembers what was asked.
    #[derive(Default)]
    pub struct FakeHttp {
        pub pages: Vec<(String, Vec<u8>)>,
        pub asked: RefCell<Vec<String>>,
    }

    impl Http for FakeHttp {
        fn get(&self, url: &str, out: &mut dyn Write) -> io::Result<()> {
            self.asked.borrow_mut().push(url.into());
            let page = self.pages.iter().find(|p| url.ends_with(&p.0));
            out.write_all(&page.ok_or_else(|| io::Error::other("404"))?.1)
        }
    }

    fn serving(end: &str, body: &str) -> FakeHttp {
        FakeHttp {
            pages: vec![(end.into(), body.into())],
            ..Default::default()
        }
    }

    #[test]
    fn latest_is_the_highest_version_without_pre_release() {
        let entry = |tag: &str, draft: bool, pre: bool| {
            format!(r#"{{"tag_name":"{tag}","draft":{draft},"prerelease":{pre}}}"#)
        };
        let list = [
            entry("v0.9.0", false, false),
            entry("v0.10.1", false, false),
            entry("v0.10.0", false, false),
            entry("v1.0.0-rc.1", false, false),
            entry("v2.0.0", false, true),
            entry("v3.0.0", true, false),
            entry("nightly", false, false),
        ]
        .join(",");
        let http = serving("per_page=100", &format!("[{list}]"));
        assert_eq!(GitHub(&http).latest().unwrap(), Version::new(0, 10, 1));
        for body in ["[]", "{}", "nonsense"] {
            let e = GitHub(&serving("per_page=100", body)).latest().unwrap_err();
            assert_eq!(e.code, "network_error", "{body}");
        }
    }

    #[test]
    fn checksums_by_target() {
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        let body = format!(
            "{a}  spillway\n{a}  spillway-project\n\
             {b} *spillway-project-x86_64-pc-windows-msvc.exe\n{a}  spillway-env\n"
        );
        let http = serving("v1.2.3/checksums.txt", &body);
        let sums = GitHub(&http).checksums(&Version::new(1, 2, 3)).unwrap();
        assert_eq!(
            sums,
            BTreeMap::from([
                ("x86_64-pc-windows-msvc".to_string(), b.clone()),
                ("x86_64-unknown-linux-gnu".to_string(), a.clone()),
            ])
        );
        for bad in [
            String::new(),
            "abc  spillway-project\n".into(),
            format!("{a}  spillway-project\n{b}  spillway-project\n"),
        ] {
            let http = serving("checksums.txt", &bad);
            assert!(GitHub(&http).checksums(&Version::new(1, 0, 0)).is_err());
        }
    }

    #[test]
    fn asset_names_match_their_target() {
        for t in [
            UNSUFFIXED_TARGET,
            "aarch64-apple-darwin",
            "x86_64-pc-windows-msvc",
        ] {
            assert_eq!(target_of(&asset_of(t)).as_deref(), Some(t));
        }
        assert_eq!(target_of("spillway-project-../x"), None);
    }
}
