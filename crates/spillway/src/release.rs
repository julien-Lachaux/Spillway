//! The release of this client's version: whether it can be pinned by a project, and installing one
//! of its programs for this account. Downloads follow the rules of `spillway-project`: from the
//! releases of Spillway only, checked against their checksums, which must be signed when this
//! workstation holds the release key.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use spillway_common::release::{
    self, asset_name, Curl, Http, ReleaseKey, DOWNLOADS, KEY_FILE, MAX_KEY,
};
use spillway_routing::plain;

use crate::environments;
use crate::failure::{coded, failed, Failure};
use crate::programs;

const MAX_TEXT: usize = 8 * 1024 * 1024;
/// Largest program accepted.
const MAX_PROGRAM: u64 = 512 * 1024 * 1024;

pub struct Published {
    /// The SHA-256 of each file.
    sums: BTreeMap<String, String>,
    /// Its signature was checked with the release key.
    pub signed: bool,
}

pub fn curl() -> Curl {
    Curl {
        program: "curl".into(),
        user_agent: "spillway",
        // Windows: without the system's variables, `curl` cannot open a connection.
        clean_env: false,
    }
}

/// The release of `version`, or why a project could not pin it.
pub fn published(version: &str) -> Result<Published, Failure> {
    published_from(&curl(), version, key()?.as_ref())
}

fn published_from(
    http: &dyn Http,
    version: &str,
    key: Option<&ReleaseKey>,
) -> Result<Published, Failure> {
    let get = |file: &str| release::text(http, &format!("{DOWNLOADS}/v{version}/{file}"), MAX_TEXT);
    let unreachable = |e: io::Error| {
        coded(
            "release_unreachable",
            format!("cannot read the releases: {}", plain(&e.to_string())),
        )
    };
    let bad = |why: String| coded("release_signature", format!("Spillway {version}: {why}"));
    let text = get("checksums.txt").map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => coded(
            "release_missing",
            format!("Spillway {version} is not published: a project cannot pin it"),
        ),
        _ => unreachable(e),
    })?;
    if let Some(key) = key {
        let signature = get("checksums.txt.minisig").map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => bad("the release has no signature".into()),
            _ => unreachable(e),
        })?;
        key.verify(&text, &signature, version).map_err(bad)?;
    }
    let sums = release::checksums(&text)
        .ok_or_else(|| bad("the list of checksums is not valid".into()))?;
    Ok(Published {
        sums,
        signed: key.is_some(),
    })
}

/// Whether the signature of a release can be checked here.
pub fn has_key() -> Result<bool, Failure> {
    Ok(key()?.is_some())
}

/// The release key of this workstation: root's, else the operator's, as `spillway-project`. One
/// that cannot be used is an error, never "no key".
fn key() -> Result<Option<ReleaseKey>, Failure> {
    let user = environments::folder().map_err(failed)?.join("release.pub");
    let system = (!cfg!(windows)).then(|| Path::new("/").join(KEY_FILE));
    key_of(system.into_iter().chain([user]))
}

fn key_of(files: impl IntoIterator<Item = PathBuf>) -> Result<Option<ReleaseKey>, Failure> {
    for file in files {
        if fs::symlink_metadata(&file).is_err_and(|e| e.kind() == io::ErrorKind::NotFound) {
            continue;
        }
        // Checked before opening: opening a named pipe would block.
        let text = fs::metadata(&file)
            .ok()
            .filter(|m| m.is_file())
            .and_then(|_| {
                let mut text = String::new();
                let file = File::open(&file).ok()?;
                file.take(MAX_KEY).read_to_string(&mut text).ok()?;
                Some(text)
            });
        return match text.as_deref().and_then(ReleaseKey::decode) {
            Some(key) => Ok(Some(key)),
            None => Err(coded(
                "release_signature",
                format!(
                    "{} is not a usable release key",
                    plain(&file.display().to_string())
                ),
            )),
        };
    }
    Ok(None)
}

/// The target triple this client was built for, as release files are named.
fn target() -> String {
    let system = if cfg!(target_os = "macos") {
        "apple-darwin"
    } else if cfg!(windows) {
        "pc-windows-msvc"
    } else {
        "unknown-linux-gnu"
    };
    format!("{}-{system}", std::env::consts::ARCH)
}

/// Install `program` at this client's version in the folder of the application, without any
/// administrator right.
pub fn install(program: &str) -> Result<PathBuf, Failure> {
    let folder =
        programs::own_folder().ok_or_else(|| failed("cannot find the folder of the account"))?;
    let version = spillway_common::version();
    let published = published(version)?;
    install_from(&curl(), &published, program, version, &folder)
}

fn install_from(
    http: &dyn Http,
    published: &Published,
    program: &str,
    version: &str,
    folder: &Path,
) -> Result<PathBuf, Failure> {
    let asset = asset_name(program, &target());
    let expected = published.sums.get(&asset).ok_or_else(|| {
        coded(
            "release_no_program",
            format!("Spillway {version} has no {program} for this system"),
        )
    })?;
    let cannot = |e: io::Error| failed(format!("cannot install {program}: {e}"));
    fs::create_dir_all(folder).map_err(cannot)?;
    #[cfg(unix)]
    fs::set_permissions(folder, std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .map_err(cannot)?;
    // Beside its place, under a name nothing runs, until it is checked.
    let staged = Staged(folder.join(format!(".new-{}", programs::file_name(program))));
    let _ = fs::remove_file(&staged.0);
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o700);
    let mut file = options.open(&staged.0).map_err(cannot)?;
    let mut out = Hashed {
        file: &mut file,
        hasher: Sha256::new(),
        left: MAX_PROGRAM,
    };
    http.get(&format!("{DOWNLOADS}/v{version}/{asset}"), &mut out)
        .map_err(|e| {
            coded(
                "release_unreachable",
                format!("cannot download {program}: {}", plain(&e.to_string())),
            )
        })?;
    let found: String = out
        .hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if found != *expected {
        return Err(coded(
            "release_signature",
            format!("the download of {program} is not the published file: nothing was installed"),
        ));
    }
    file.sync_all().map_err(cannot)?;
    // Closed before it is run: a file open for writing cannot be.
    drop(file);
    if programs::version_of(&staged.0, program).as_deref() != Some(version) {
        return Err(failed(format!(
            "the downloaded {program} does not run here: nothing was installed"
        )));
    }
    let place = folder.join(programs::file_name(program));
    fs::rename(&staged.0, &place).map_err(cannot)?;
    Ok(place)
}

/// A file that is not in its place yet: erased when dropped.
struct Staged(PathBuf);

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Writes and hashes, up to a size.
struct Hashed<'a> {
    file: &'a mut File,
    hasher: Sha256,
    left: u64,
}

impl Write for Hashed<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.left = self
            .left
            .checked_sub(bytes.len() as u64)
            .ok_or_else(|| io::Error::other("the file is too large"))?;
        self.file.write_all(bytes)?;
        self.hasher.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Files by the end of their address.
    struct Files(Vec<(&'static str, Vec<u8>)>);

    impl Http for Files {
        fn get(&self, url: &str, out: &mut dyn Write) -> io::Result<()> {
            match self.0.iter().find(|(end, _)| url.ends_with(end)) {
                Some((_, body)) => out.write_all(body),
                None => Err(io::Error::new(io::ErrorKind::NotFound, "404")),
            }
        }
    }

    struct Down;

    impl Http for Down {
        fn get(&self, _: &str, _: &mut dyn Write) -> io::Result<()> {
            Err(io::Error::other("no such host"))
        }
    }

    fn code<T>(result: Result<T, Failure>) -> String {
        result.err().expect("a failure").code
    }

    fn a_key() -> ReleaseKey {
        ReleaseKey::decode(
            "untrusted comment: x\nRWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3",
        )
        .unwrap()
    }

    #[test]
    fn a_release_must_be_published_and_signed_when_there_is_a_key() {
        let sums = format!("{}  spillway-project\n", "a".repeat(64)).into_bytes();
        let http = Files(vec![("/v1.2.3/checksums.txt", sums.clone())]);
        let found = published_from(&http, "1.2.3", None).unwrap();
        assert!(!found.signed);
        assert_eq!(found.sums.len(), 1);
        assert_eq!(
            code(published_from(&http, "1.2.4", None)),
            "release_missing"
        );
        assert_eq!(
            code(published_from(&Down, "1.2.3", None)),
            "release_unreachable"
        );
        // A key, and no signature or one that is not of this file.
        let key = a_key();
        assert_eq!(
            code(published_from(&http, "1.2.3", Some(&key))),
            "release_signature"
        );
        let http = Files(vec![
            ("checksums.txt", sums),
            ("checksums.txt.minisig", b"nonsense".to_vec()),
        ]);
        assert_eq!(
            code(published_from(&http, "1.2.3", Some(&key))),
            "release_signature"
        );
        let http = Files(vec![("checksums.txt", b"nonsense".to_vec())]);
        assert_eq!(
            code(published_from(&http, "1.2.3", None)),
            "release_signature"
        );
    }

    #[test]
    fn a_key_that_cannot_be_used_is_not_an_absent_key() {
        let dir = tempfile::tempdir().unwrap();
        let [none, bad] = ["none", "bad"].map(|n| dir.path().join(n));
        fs::write(&bad, "nonsense").unwrap();
        assert!(key_of([none.clone()]).unwrap().is_none());
        assert_eq!(code(key_of([none, bad])), "release_signature");
        assert_eq!(
            code(key_of([dir.path().to_path_buf()])),
            "release_signature"
        );
    }

    #[cfg(unix)]
    #[test]
    fn only_the_published_program_is_installed() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("spillway/bin");
        let good = b"#!/bin/sh\necho 'spillway-project 1.2.3'\n".to_vec();
        let hash = |bytes: &[u8]| -> String {
            Sha256::digest(bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect()
        };
        let asset: &'static str = asset_name("spillway-project", &target()).leak();
        let install = |body: &[u8], sum: String, version: &str| {
            let published = Published {
                sums: BTreeMap::from([(asset.to_string(), sum)]),
                signed: false,
            };
            install_from(
                &Files(vec![(asset, body.to_vec())]),
                &published,
                "spillway-project",
                version,
                &folder,
            )
        };
        let files = || fs::read_dir(&folder).unwrap().count();
        assert_eq!(
            code(install(b"other", hash(&good), "1.2.3")),
            "release_signature"
        );
        assert_eq!(files(), 0, "nothing is left");
        // The right file, which says another version.
        assert_eq!(code(install(&good, hash(&good), "1.2.4")), "failed");
        assert_eq!(files(), 0);

        let place = install(&good, hash(&good), "1.2.3").unwrap();
        assert_eq!(fs::read(&place).unwrap(), good);
        // Again, over the one that is there.
        install(&good, hash(&good), "1.2.3").unwrap();
        assert_eq!(files(), 1);

        let none = Published {
            sums: BTreeMap::new(),
            signed: false,
        };
        assert_eq!(
            code(install_from(
                &Down,
                &none,
                "spillway-project",
                "1.2.3",
                &folder
            )),
            "release_no_program"
        );
    }
}
