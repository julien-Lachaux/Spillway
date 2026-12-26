//! The launcher: every `spillway-project` hands over to the version the project pins.
//!
//! FROZEN CONTRACT between versions: the lock fields `lock_format` and `version`, the variable
//! `SPILLWAY_PROJECT_DISPATCHED`, the cache layout, and exit status 4 for a missing or corrupt
//! version. Changing any of them breaks launchers already installed.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use semver::Version;
use spillway_common::release::ReleaseKey;

use crate::cache::{Cache, ReleaseSource};
use crate::lock::Header;
use crate::output::Problem;
use crate::paths::LOCK;

/// Set, to the pinned version, on a binary started by a launcher: it never dispatches again.
pub const DISPATCHED: &str = "SPILLWAY_PROJECT_DISPATCHED";

#[derive(Debug, PartialEq, Eq)]
pub enum Plan {
    /// This binary is the pinned version.
    RunHere,
    /// Start this cached binary, whose checksum was just verified.
    Start(PathBuf),
}

/// Decide who runs the command. Without a `source`, a missing version is an error and the network
/// is never used. When `key` gives a release key, a cached binary is started only if its release
/// is signed with it.
pub fn plan(
    own: &Version,
    dispatched: bool,
    header: &Header,
    cache: &dyn Fn() -> Result<Cache, Problem>,
    target: &str,
    source: Option<&dyn ReleaseSource>,
    key: &dyn Fn() -> Result<Option<ReleaseKey>, Problem>,
) -> Result<Plan, Problem> {
    let version = &header.version;
    if version == own {
        return Ok(Plan::RunHere);
    }
    if dispatched {
        return Err(Problem::error(
            "version_not_installed",
            LOCK,
            format!(
                "the project pins Spillway {version}, but the binary started for it is {own} \
                 ({DISPATCHED} is set)."
            ),
        ));
    }
    let sha256 = header.checksums.get(target).ok_or_else(|| {
        Problem::error(
            "version_not_installed",
            LOCK,
            format!("Spillway {version} has no binary for this machine ({target})."),
        )
    })?;
    let cache = cache()?;
    let key = key()?;
    let proven = |binary: PathBuf| match &key {
        Some(key) => cache
            .proven(&binary, version, target, sha256, key)
            .map(|()| Plan::Start(binary)),
        None => Ok(Plan::Start(binary)),
    };
    if let Some(source) = source {
        let Some(key) = &key else {
            let binary = cache.find_or_install(version, target, sha256, source)?;
            return proven(binary);
        };
        if let Some(binary) = cache.find(version, sha256)? {
            if let Ok(plan) = proven(binary) {
                return Ok(plan);
            }
        }
        // Verified before the binary is downloaded.
        let signed = source.signed(version, key)?;
        signed.covers(key, version, target, sha256)?;
        let binary = cache.find_or_install(version, target, sha256, source)?;
        cache.keep(version, &signed)?;
        return proven(binary);
    }
    let binary = cache.find(version, sha256)?.ok_or_else(|| {
        Problem::error(
            "version_not_installed",
            LOCK,
            format!("Spillway {version}, pinned by the project, is not installed on this machine."),
        )
        .fix("This command never downloads it: install that version in the cache first.")
    })?;
    proven(binary)
}

/// Start the pinned binary with the same arguments. Only returns the exit status where a process
/// cannot be replaced, or the error.
pub fn start(binary: &Path, version: &Version, args: &[OsString]) -> Result<u8, Problem> {
    let mut cmd = Command::new(binary);
    cmd.args(args).env(DISPATCHED, version.to_string());
    let failed = |e: std::io::Error| {
        Problem::io(
            &binary.display().to_string(),
            format!("cannot start spillway-project {version}: {e}."),
        )
    };
    #[cfg(unix)]
    {
        // Same process: signals and the exit status need no relay.
        use std::os::unix::process::CommandExt;
        Err(failed(cmd.exec()))
    }
    #[cfg(not(unix))]
    {
        let status = cmd.status().map_err(failed)?;
        Ok(status
            .code()
            .and_then(|c| u8::try_from(c).ok())
            .unwrap_or(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::tests::{sha, FakeSource};
    use std::collections::BTreeMap;

    const OWN: Version = Version::new(1, 0, 0);

    fn no_key() -> Result<Option<ReleaseKey>, Problem> {
        Ok(None)
    }

    fn header(version: Version) -> Header {
        Header {
            version,
            checksums: BTreeMap::from([("t".to_string(), sha())]),
        }
    }

    fn no_cache() -> Result<Cache, Problem> {
        panic!("the cache must not be used")
    }

    #[test]
    fn the_pinned_version_itself_runs_in_place() {
        for dispatched in [false, true] {
            let p = plan(
                &OWN,
                dispatched,
                &header(OWN),
                &no_cache,
                "t",
                None,
                &no_key,
            );
            assert_eq!(p, Ok(Plan::RunHere));
        }
    }

    #[test]
    fn a_dispatched_binary_never_dispatches_again() {
        let h = header(Version::new(2, 0, 0));
        let e = plan(&OWN, true, &h, &no_cache, "t", None, &no_key).unwrap_err();
        assert_eq!(e.code, "version_not_installed");
    }

    #[test]
    fn another_version_comes_from_the_cache_and_only_a_source_may_fetch_it() {
        let dir = tempfile::tempdir().unwrap();
        let cache = || Ok(Cache::new(dir.path().join("c")));
        // Older and newer alike: the pin decides, never "latest".
        for version in [Version::new(0, 9, 0), Version::new(2, 0, 0)] {
            let h = header(version.clone());
            let e = plan(&OWN, false, &h, &cache, "t", None, &no_key).unwrap_err();
            assert_eq!(e.code, "version_not_installed");
            assert!(e.message.contains(&version.to_string()));

            let source = FakeSource::default();
            let fetched = plan(&OWN, false, &h, &cache, "t", Some(&source), &no_key).unwrap();
            assert!(matches!(&fetched, Plan::Start(p) if p.is_file()));
            assert_eq!(
                plan(&OWN, false, &h, &cache, "t", None, &no_key),
                Ok(fetched)
            );
        }
    }

    #[test]
    fn a_cached_binary_that_does_not_match_the_lock_is_not_started() {
        let dir = tempfile::tempdir().unwrap();
        let cache = || Ok(Cache::new(dir.path().join("c")));
        let mut h = header(Version::new(2, 0, 0));
        plan(
            &OWN,
            false,
            &h,
            &cache,
            "t",
            Some(&FakeSource::default()),
            &no_key,
        )
        .unwrap();
        h.checksums.insert("t".into(), "0".repeat(64));
        let e = plan(&OWN, false, &h, &cache, "t", None, &no_key).unwrap_err();
        assert_eq!(e.code, "binary_checksum_mismatch");
    }

    #[test]
    fn a_version_without_a_binary_for_this_machine_is_refused() {
        let h = header(Version::new(2, 0, 0));
        let e = plan(&OWN, false, &h, &no_cache, "other", None, &no_key).unwrap_err();
        assert_eq!(e.code, "version_not_installed");
        assert!(e.message.contains("other"));
    }
}
