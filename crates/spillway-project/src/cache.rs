//! The cache of pinned versions on this machine. FROZEN CONTRACT, shared with every other version
//! of the launcher: `<cache>/<version>/spillway-project` (`.exe` on Windows).

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use semver::Version;
use spillway_common::release::ReleaseKey;

use crate::fingerprint::{self, Hasher};
use crate::output::Problem;
use crate::release::Signed;

const BINARY: &str = if cfg!(windows) {
    "spillway-project.exe"
} else {
    "spillway-project"
};

/// Largest release binary accepted.
const MAX_BINARY: u64 = 512 * 1024 * 1024;

/// Largest checksum file, signature or release list read.
pub const MAX_TEXT: usize = 8 * 1024 * 1024;

/// Kept beside a binary of the user's cache that was taken with a release key.
const SUMS: &str = "checksums.txt";
const SIGNATURE: &str = "checksums.txt.minisig";

/// Where releases come from. Only init, sync, upgrade and fetch may be given one: `check` never
/// downloads anything.
pub trait ReleaseSource {
    /// Write the release binary of `version` for `target` to `out`.
    fn binary(&self, version: &Version, target: &str, out: &mut dyn Write) -> io::Result<()>;

    /// The checksum list of `version` and its signature, verified with `key`.
    fn signed(&self, version: &Version, key: &ReleaseKey) -> Result<Signed, Problem>;
}

/// The system cache of runners: owned by root, looked up before the user's. Nothing here fills it.
#[cfg(unix)]
const SYSTEM: &str = "/var/cache/spillway/project";

/// The caches of this machine: the root-owned system one first, then the user's.
pub fn on_this_machine() -> Result<Cache, Problem> {
    let cache = Cache::new(cache_dir(&|name| std::env::var_os(name))?);
    #[cfg(unix)]
    let cache = cache.with_system(PathBuf::from(SYSTEM), 0);
    Ok(cache)
}

/// The user's cache folder. The ONLY place that decides it.
pub fn cache_dir(var: &dyn Fn(&str) -> Option<OsString>) -> Result<PathBuf, Problem> {
    // A relative value is ignored, as the XDG specification asks.
    let absolute = |name: &str| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let (base, needed) = if cfg!(windows) {
        (absolute("LOCALAPPDATA"), "LOCALAPPDATA")
    } else {
        let home = || absolute("HOME").map(|h| h.join(".cache"));
        (
            absolute("XDG_CACHE_HOME").or_else(home),
            "XDG_CACHE_HOME or HOME",
        )
    };
    base.map(|b| b.join("spillway").join("project"))
        .ok_or_else(|| {
            Problem::io(
                "",
                format!("cannot find the cache folder: set {needed} to an absolute path."),
            )
        })
}

/// The target triple this binary was built for, as named in the lock.
pub fn target() -> String {
    let arch = std::env::consts::ARCH;
    let system = if cfg!(target_os = "macos") {
        "apple-darwin"
    } else if cfg!(all(windows, target_env = "gnu")) {
        "pc-windows-gnu"
    } else if cfg!(windows) {
        "pc-windows-msvc"
    } else if cfg!(target_env = "musl") {
        "unknown-linux-musl"
    } else {
        "unknown-linux-gnu"
    };
    format!("{arch}-{system}")
}

pub struct Cache {
    dir: PathBuf,
    /// A read-only cache and the user id that must own it.
    #[cfg(unix)]
    system: Option<(PathBuf, u32)>,
}

impl Cache {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            #[cfg(unix)]
            system: None,
        }
    }

    #[cfg(unix)]
    pub fn with_system(mut self, dir: PathBuf, owner: u32) -> Self {
        self.system = Some((dir, owner));
        self
    }

    /// The binary of `version` in the system cache, after checking who can change it and what it
    /// is. A wrong one is refused, never replaced by the user's.
    #[cfg(unix)]
    fn find_in_system(&self, version: &Version, sha256: &str) -> Result<Option<PathBuf>, Problem> {
        use std::os::unix::fs::MetadataExt;
        let Some((dir, owner)) = &self.system else {
            return Ok(None);
        };
        let folder = dir.join(version.to_string());
        let path = folder.join(BINARY);
        for p in [dir, &folder, &path] {
            let shown = p.display().to_string();
            let meta = match fs::symlink_metadata(p) {
                Ok(m) => m,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(Problem::io(&shown, format!("cannot read the cache: {e}."))),
            };
            if meta.is_symlink() || meta.uid() != *owner || meta.mode() & 0o022 != 0 {
                return Err(Problem::io(
                    &shown,
                    "the system cache must belong to root and be writable by root only.",
                ));
            }
        }
        verify(&path, version, sha256).map(Some)
    }

    #[cfg(not(unix))]
    fn find_in_system(&self, _: &Version, _: &str) -> Result<Option<PathBuf>, Problem> {
        Ok(None)
    }

    /// Remove every version of the user's cache that `keep` does not name. Manual only.
    pub fn prune(&self, keep: &[Version]) -> Result<Vec<Version>, Problem> {
        let shown = self.dir.display().to_string();
        let io = |e: io::Error| Problem::io(&shown, format!("cannot clean the cache: {e}."));
        if !self.dir.is_dir() {
            return Ok(Vec::new());
        }
        let guard = File::create(self.dir.join(".install.lock")).map_err(io)?;
        guard.lock().map_err(io)?;
        let mut removed = Vec::new();
        for entry in fs::read_dir(&self.dir).map_err(io)? {
            let entry = entry.map_err(io)?;
            // Only what this program created: a real folder named by an exact version.
            let name = entry.file_name();
            let Some(version) = name.to_str().and_then(crate::lock::exact_version) else {
                continue;
            };
            if keep.contains(&version) || !entry.file_type().map_err(io)?.is_dir() {
                continue;
            }
            for file in [BINARY, SUMS, SIGNATURE] {
                match fs::remove_file(entry.path().join(file)) {
                    Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(io(e)),
                    _ => {}
                }
            }
            fs::remove_dir(entry.path()).map_err(io)?;
            removed.push(version);
        }
        removed.sort();
        Ok(removed)
    }

    fn binary(&self, version: &Version) -> PathBuf {
        self.dir.join(version.to_string()).join(BINARY)
    }

    /// The cached binary of `version`, after checking it against `sha256`. Reads only.
    /// `Ok(None)` when it is not installed.
    pub fn find(&self, version: &Version, sha256: &str) -> Result<Option<PathBuf>, Problem> {
        if let Some(path) = self.find_in_system(version, sha256)? {
            return Ok(Some(path));
        }
        let path = self.binary(version);
        match fs::metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => {
                return Err(Problem::io(
                    &path.display().to_string(),
                    format!("cannot read the cached binary: {e}."),
                ))
            }
            Ok(_) => {}
        }
        self.refuse_shared(&path)?;
        verify(&path, version, sha256).map(Some)
    }

    /// Refuse to start `binary` unless the signed list kept beside it covers it. The system
    /// cache is exempt: only root writes there, and root is who gives the key.
    pub fn proven(
        &self,
        binary: &Path,
        version: &Version,
        target: &str,
        sha256: &str,
        key: &ReleaseKey,
    ) -> Result<(), Problem> {
        if !binary.starts_with(&self.dir) {
            return Ok(());
        }
        let folder = self.dir.join(version.to_string());
        let read = |name| {
            let file = folder.join(name);
            // Before opening: opening a named pipe would block.
            fs::metadata(&file).ok().filter(|m| m.is_file())?;
            let mut text = String::new();
            let mut limited = File::open(file).ok()?.take(MAX_TEXT as u64);
            limited.read_to_string(&mut text).ok()?;
            Some(text)
        };
        let (Some(sums), Some(signature)) = (read(SUMS), read(SIGNATURE)) else {
            return Err(Problem::error(
                "release_signature_invalid",
                &binary.display().to_string(),
                format!(
                    "a release key is configured and no signature is kept for Spillway {version}."
                ),
            )
            .fix("It was not run. Run `spillway-project sync`, which fetches the signature."));
        };
        Signed { sums, signature }.covers(key, version, target, sha256)
    }

    /// Keep the signed list of an installed `version`. Each file is replaced in one step; a pair
    /// left half written does not verify and is fetched again.
    pub fn keep(&self, version: &Version, signed: &Signed) -> Result<(), Problem> {
        let folder = self.dir.join(version.to_string());
        let shown = folder.display().to_string();
        let io = |e: io::Error| Problem::io(&shown, format!("cannot write to the cache: {e}."));
        create_private(&folder).map_err(io)?;
        for (name, text) in [(SUMS, &signed.sums), (SIGNATURE, &signed.signature)] {
            let tmp = folder.join(format!(".{name}-{}", std::process::id()));
            fs::write(&tmp, text).map_err(io)?;
            fs::rename(&tmp, folder.join(name)).map_err(io)?;
        }
        Ok(())
    }

    /// Refuse a cache that any account could change between the check and the start.
    #[cfg(unix)]
    fn refuse_shared(&self, binary: &Path) -> Result<(), Problem> {
        use std::os::unix::fs::PermissionsExt;
        let folder = binary.parent().unwrap_or(&self.dir);
        for p in [self.dir.as_path(), folder, binary] {
            let shown = p.display().to_string();
            let meta = fs::metadata(p)
                .map_err(|e| Problem::io(&shown, format!("cannot read the cache: {e}.")))?;
            if meta.permissions().mode() & 0o002 != 0 {
                return Err(Problem::io(
                    &shown,
                    "every account can write to this part of the cache.",
                )
                .fix("Remove that permission: chmod o-w."));
            }
        }
        Ok(())
    }

    #[cfg(not(unix))]
    fn refuse_shared(&self, _binary: &Path) -> Result<(), Problem> {
        Ok(())
    }

    /// The cached binary of `version`, downloaded first when it is missing. A download goes to a
    /// temporary file, is checked, then renamed; a lock file serialises concurrent installs.
    pub fn find_or_install(
        &self,
        version: &Version,
        target: &str,
        sha256: &str,
        source: &dyn ReleaseSource,
    ) -> Result<PathBuf, Problem> {
        if let Some(path) = self.find(version, sha256)? {
            return Ok(path);
        }
        let shown = self.dir.display().to_string();
        let io = |e: io::Error| Problem::io(&shown, format!("cannot write to the cache: {e}."));
        create_private(&self.dir).map_err(io)?;
        // Held until the end of the function, released even if the process dies.
        let guard = File::create(self.dir.join(".install.lock")).map_err(io)?;
        guard.lock().map_err(io)?;
        // Another process may have installed it while this one waited.
        if let Some(path) = self.find(version, sha256)? {
            return Ok(path);
        }

        let tmp = self.dir.join(format!(".download-{version}"));
        let result = self.download(version, target, sha256, source, &tmp);
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
    }

    fn download(
        &self,
        version: &Version,
        target: &str,
        sha256: &str,
        source: &dyn ReleaseSource,
        tmp: &Path,
    ) -> Result<PathBuf, Problem> {
        let shown = tmp.display().to_string();
        let io = |e: io::Error| Problem::io(&shown, format!("cannot write to the cache: {e}."));
        let mut out = Hashed {
            file: File::create(tmp).map_err(io)?,
            hasher: Hasher::default(),
            left: MAX_BINARY,
        };
        source.binary(version, target, &mut out).map_err(|e| {
            Problem::error(
                "network_error",
                "",
                format!("cannot download spillway-project {version} for {target}: {e}."),
            )
        })?;
        if out.hasher.hex() != sha256 {
            return Err(mismatch("", version).fix("The download was deleted. Report it."));
        }
        make_executable(&out.file).map_err(io)?;
        out.file.sync_all().map_err(io)?;
        drop(out.file);
        let path = self.binary(version);
        create_private(path.parent().expect("a binary is in a folder")).map_err(io)?;
        fs::rename(tmp, &path).map_err(io)?;
        Ok(path)
    }
}

fn verify(path: &Path, version: &Version, sha256: &str) -> Result<PathBuf, Problem> {
    let shown = path.display().to_string();
    let actual = File::open(path)
        .and_then(fingerprint::of_reader)
        .map_err(|e| Problem::io(&shown, format!("cannot read the cached binary: {e}.")))?;
    if actual != sha256 {
        return Err(mismatch(&shown, version)
            .fix("It was not run. Delete it, install the pinned version again, and report it."));
    }
    Ok(path.to_path_buf())
}

fn mismatch(path: &str, version: &Version) -> Problem {
    Problem::error(
        "binary_checksum_mismatch",
        path,
        format!("this is not the spillway-project {version} that the project's lock pins."),
    )
}

struct Hashed {
    file: File,
    hasher: Hasher,
    left: u64,
}

impl Write for Hashed {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.file.write(buf)?;
        self.left = self
            .left
            .checked_sub(n as u64)
            .ok_or_else(|| io::Error::other("the binary is too large"))?;
        self.hasher.update(&buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

fn create_private(dir: &Path) -> io::Result<()> {
    let mut b = fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(dir)
}

#[cfg(unix)]
fn make_executable(file: &File) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    file.set_permissions(fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_file: &File) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    pub const CONTENT: &[u8] = b"a release binary";

    /// A local release server: serves `CONTENT`, or fails, and counts the downloads.
    #[derive(Default)]
    pub struct FakeSource {
        pub fail: bool,
        pub downloads: AtomicUsize,
    }

    impl ReleaseSource for FakeSource {
        fn binary(&self, _: &Version, _: &str, out: &mut dyn Write) -> io::Result<()> {
            self.downloads.fetch_add(1, Ordering::SeqCst);
            out.write_all(&CONTENT[..5])?;
            if self.fail {
                return Err(io::Error::other("connection lost"));
            }
            out.write_all(&CONTENT[5..])
        }

        fn signed(&self, _: &Version, _: &ReleaseKey) -> Result<Signed, Problem> {
            unreachable!("these tests have no release key")
        }
    }

    pub fn sha() -> String {
        fingerprint::of_reader(CONTENT).unwrap()
    }

    const V: Version = Version::new(1, 2, 3);

    fn cache() -> (tempfile::TempDir, Cache) {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::new(dir.path().join("cache"));
        (dir, cache)
    }

    fn files(cache: &Cache) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(&cache.dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[cfg(unix)]
    #[test]
    fn location_per_user() {
        let dir = |vars: &'static [(&str, &str)]| {
            cache_dir(&move |n| vars.iter().find(|v| v.0 == n).map(|v| v.1.into()))
        };
        assert_eq!(
            dir(&[("XDG_CACHE_HOME", "/c"), ("HOME", "/h")]).unwrap(),
            Path::new("/c/spillway/project")
        );
        let home = Path::new("/h/.cache/spillway/project");
        assert_eq!(dir(&[("HOME", "/h")]).unwrap(), home);
        assert_eq!(
            dir(&[("XDG_CACHE_HOME", "rel"), ("HOME", "/h")]).unwrap(),
            home
        );
        assert_eq!(dir(&[]).unwrap_err().code, "io_error");
    }

    #[test]
    fn a_missing_version_is_installed_once() {
        let (_d, cache) = cache();
        let source = FakeSource::default();
        assert_eq!(cache.find(&V, &sha()).unwrap(), None);
        for _ in 0..2 {
            let path = cache.find_or_install(&V, "t", &sha(), &source).unwrap();
            assert_eq!(fs::read(&path).unwrap(), CONTENT);
            assert!(path.ends_with(Path::new("1.2.3").join(BINARY)));
        }
        assert_eq!(source.downloads.load(Ordering::SeqCst), 1);
        assert_eq!(files(&cache), [".install.lock", "1.2.3"]);
    }

    #[test]
    fn a_wrong_or_broken_download_leaves_nothing() {
        let (_d, cache) = cache();
        let wrong = cache.find_or_install(&V, "t", &"0".repeat(64), &FakeSource::default());
        assert_eq!(wrong.unwrap_err().code, "binary_checksum_mismatch");
        let broken = FakeSource {
            fail: true,
            ..Default::default()
        };
        let e = cache.find_or_install(&V, "t", &sha(), &broken).unwrap_err();
        assert_eq!(e.code, "network_error");
        assert!(e.message.contains("1.2.3"), "{}", e.message);
        assert_eq!(files(&cache), [".install.lock"]);
    }

    #[test]
    fn a_changed_cached_binary_is_refused_and_not_replaced_silently() {
        let (_d, cache) = cache();
        let source = FakeSource::default();
        let path = cache.find_or_install(&V, "t", &sha(), &source).unwrap();
        fs::write(&path, "tampered").unwrap();
        for e in [
            cache.find(&V, &sha()).unwrap_err(),
            cache.find_or_install(&V, "t", &sha(), &source).unwrap_err(),
        ] {
            assert_eq!(e.code, "binary_checksum_mismatch");
        }
        assert_eq!(source.downloads.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn concurrent_installs_download_once() {
        let (_d, cache) = cache();
        let source = FakeSource::default();
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| cache.find_or_install(&V, "t", &sha(), &source).unwrap());
            }
        });
        assert_eq!(source.downloads.load(Ordering::SeqCst), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_world_writable_cache_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let (_d, cache) = cache();
        cache
            .find_or_install(&V, "t", &sha(), &FakeSource::default())
            .unwrap();
        let mode = |m| fs::set_permissions(&cache.dir, fs::Permissions::from_mode(m)).unwrap();
        mode(0o777);
        assert_eq!(cache.find(&V, &sha()).unwrap_err().code, "io_error");
        mode(0o755);
        assert!(cache.find(&V, &sha()).unwrap().is_some());
    }

    #[cfg(unix)]
    #[test]
    fn the_system_cache_comes_first_and_must_belong_to_its_owner() {
        use std::os::unix::fs::MetadataExt;
        let (_d, system) = cache();
        let path = system
            .find_or_install(&V, "t", &sha(), &FakeSource::default())
            .unwrap();
        let me = fs::metadata(&path).unwrap().uid();
        let user = |owner| {
            let dir = system.dir.with_file_name("user");
            Cache::new(dir).with_system(system.dir.clone(), owner)
        };
        assert_eq!(user(me).find(&V, &sha()).unwrap(), Some(path.clone()));
        let e = user(me + 1).find(&V, &sha()).unwrap_err();
        assert_eq!(e.code, "io_error");
        fs::write(&path, "tampered").unwrap();
        let e = user(me).find(&V, &sha()).unwrap_err();
        assert_eq!(e.code, "binary_checksum_mismatch");
    }

    #[test]
    fn prune_removes_only_the_versions_not_kept() {
        let (_d, cache) = cache();
        for v in [V, Version::new(2, 0, 0)] {
            cache
                .find_or_install(&v, "t", &sha(), &FakeSource::default())
                .unwrap();
        }
        fs::create_dir(cache.dir.join("not-a-version")).unwrap();
        assert_eq!(cache.prune(&[V]).unwrap(), [Version::new(2, 0, 0)]);
        assert_eq!(files(&cache), [".install.lock", "1.2.3", "not-a-version"]);
    }
}
