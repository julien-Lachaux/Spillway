//! Where the matrix file is, and how it is read.

use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::{plain, Matrix, Problem};

/// A matrix is a few kilobytes: anything far larger is not one.
pub const MAX_BYTES: u64 = 256 * 1024;

/// Why there is no matrix.
#[derive(Debug)]
pub enum LoadError {
    /// No such file, not a regular file, or too large.
    Unusable(String),
    /// The file exists and could not be read.
    Io(String),
    /// Read, and refused.
    Invalid(Vec<Problem>),
}

/// `spillway/routing.toml` under `%APPDATA%` on Windows, and elsewhere under
/// `$XDG_CONFIG_HOME` or `$HOME/.config`. `var` reads the environment.
pub fn default_path(var: &dyn Fn(&str) -> Option<OsString>) -> Result<PathBuf, String> {
    // A relative value is ignored, as the XDG specification asks.
    let absolute = |name: &str| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let (base, needed) = if cfg!(windows) {
        (absolute("APPDATA"), "APPDATA")
    } else {
        (
            absolute("XDG_CONFIG_HOME").or_else(|| absolute("HOME").map(|h| h.join(".config"))),
            "XDG_CONFIG_HOME or HOME",
        )
    };
    base.map(|b| b.join("spillway").join("routing.toml"))
        .ok_or_else(|| {
            format!("cannot find the configuration folder: set {needed} to an absolute path, or give --file.")
        })
}

/// Read and check the matrix at `path`.
pub fn load(path: &Path) -> Result<Matrix, LoadError> {
    let shown = plain(&path.display().to_string());
    let io = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::NotFound => LoadError::Unusable(format!("no matrix file at {shown}.")),
        _ => LoadError::Io(format!("cannot read {shown}: {e}.")),
    };
    // Checked before opening: opening a named pipe would block.
    if !fs::metadata(path).map_err(io)?.is_file() {
        return Err(LoadError::Unusable(format!("{shown} is not a file.")));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(io)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(io)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(LoadError::Unusable(format!(
            "{shown} is larger than {MAX_BYTES} bytes."
        )));
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| LoadError::Unusable(format!("{shown} is not UTF-8.")))?;
    Matrix::parse(&text).map_err(LoadError::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| OsString::from(v))
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn xdg_config_home_wins_over_home_and_relative_values_are_ignored() {
        let path = |pairs: &[(&str, &str)]| default_path(&env(pairs));
        assert_eq!(
            path(&[("XDG_CONFIG_HOME", "/x"), ("HOME", "/h")]).unwrap(),
            Path::new("/x/spillway/routing.toml")
        );
        assert_eq!(
            path(&[("XDG_CONFIG_HOME", "rel"), ("HOME", "/h")]).unwrap(),
            Path::new("/h/.config/spillway/routing.toml")
        );
        assert!(path(&[]).unwrap_err().contains("--file"));
    }

    #[cfg(windows)]
    #[test]
    fn appdata_is_used_on_windows() {
        assert_eq!(
            default_path(&env(&[("APPDATA", "C:\\a")])).unwrap(),
            Path::new("C:\\a\\spillway\\routing.toml")
        );
        assert!(default_path(&env(&[])).is_err());
    }

    #[test]
    fn a_missing_file_a_folder_and_a_huge_file_are_unusable() {
        let dir = tempfile::tempdir().unwrap();
        let huge = dir.path().join("huge.toml");
        fs::write(&huge, vec![b'#'; MAX_BYTES as usize + 1]).unwrap();
        for path in [dir.path().join("absent"), dir.path().to_path_buf(), huge] {
            assert!(
                matches!(load(&path), Err(LoadError::Unusable(_))),
                "{path:?}"
            );
        }
    }
}
