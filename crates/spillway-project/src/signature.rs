//! The public half of the release key on this machine. It is given by root or by the person who
//! runs the command, never by a project, and none is compiled in. With a key, the checksums of a
//! release must carry its signature; without one, they are taken as they are.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use spillway_common::release::{ReleaseKey, MAX_KEY};

use crate::output::Problem;

/// The files that may hold the key, root's first: the first that exists is the key.
pub fn key_files() -> Vec<PathBuf> {
    files(&|name| std::env::var_os(name), system_file())
}

#[cfg(unix)]
fn system_file() -> Option<PathBuf> {
    // Tests stand a folder in for `/`, in debug builds only.
    let root = cfg!(debug_assertions)
        .then(|| std::env::var_os("SPILLWAY_TEST_ROOT"))
        .flatten()
        .map_or_else(|| PathBuf::from("/"), PathBuf::from);
    Some(root.join(spillway_common::release::KEY_FILE))
}

#[cfg(not(unix))]
fn system_file() -> Option<PathBuf> {
    None
}

fn files(var: &dyn Fn(&str) -> Option<OsString>, system: Option<PathBuf>) -> Vec<PathBuf> {
    // A relative value is ignored, as for the cache: it would be read from the project.
    let absolute = |name: &str| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let config = if cfg!(windows) {
        absolute("APPDATA")
    } else {
        absolute("XDG_CONFIG_HOME").or_else(|| absolute("HOME").map(|h| h.join(".config")))
    };
    let user = config.map(|c| c.join("spillway").join("release.pub"));
    system.into_iter().chain(user).collect()
}

/// The key of the first of `files` that exists, `None` when none does. A file that is there and
/// cannot be used is an error: the next one is not tried.
pub fn load(files: &[PathBuf]) -> Result<Option<ReleaseKey>, Problem> {
    for file in files {
        match fs::symlink_metadata(file) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            _ => return read(file).map(Some),
        }
    }
    Ok(None)
}

fn read(file: &Path) -> Result<ReleaseKey, Problem> {
    let shown = file.display().to_string();
    let unusable = || {
        Problem::io(&shown, "this is not a usable release key.")
            .fix("Put the public key of the releases there, or remove the file.")
    };
    // Before opening: opening a named pipe would block.
    if !fs::metadata(file).map_err(|_| unusable())?.is_file() {
        return Err(unusable());
    }
    let mut text = String::new();
    File::open(file)
        .and_then(|f| f.take(MAX_KEY).read_to_string(&mut text))
        .map_err(|_| unusable())?;
    ReleaseKey::decode(&text).ok_or_else(unusable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn root_then_the_person_never_a_relative_folder() {
        let list = |vars: &'static [(&str, &str)]| {
            let var = move |n: &str| vars.iter().find(|v| v.0 == n).map(|v| v.1.into());
            files(&var, Some("/etc/k".into()))
        };
        let paths = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
        assert_eq!(
            list(&[("XDG_CONFIG_HOME", "/c"), ("HOME", "/h")]),
            paths(&["/etc/k", "/c/spillway/release.pub"])
        );
        assert_eq!(
            list(&[("XDG_CONFIG_HOME", "rel"), ("HOME", "/h")]),
            paths(&["/etc/k", "/h/.config/spillway/release.pub"])
        );
        assert_eq!(list(&[("HOME", ".")]), paths(&["/etc/k"]));
    }
}
