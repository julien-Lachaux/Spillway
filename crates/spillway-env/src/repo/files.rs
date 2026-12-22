//! Files and folders of the account that hold keys or configuration: private, written in one
//! step, never through a symbolic link left in the way.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

pub fn private_folder(folder: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)
}

/// Replace `file` by `bytes`, readable by this account only.
pub fn write_private(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut name = file
        .file_name()
        .ok_or_else(|| io::Error::other("no file name"))?
        .to_os_string();
    name.push(format!(".new-{}", std::process::id()));
    let new = file.with_file_name(name);
    let _ = fs::remove_file(&new);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options
        .open(&new)
        .and_then(|mut f| f.write_all(bytes))
        .and_then(|()| fs::rename(&new, file));
    if written.is_err() {
        let _ = fs::remove_file(&new);
    }
    written
}

/// Whether `path` is a folder itself, not a link to one.
pub fn is_real_folder(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_link_in_the_way_is_replaced_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("a/b");
        private_folder(&folder).unwrap();
        let target = dir.path().join("target");
        fs::write(&target, "kept").unwrap();
        let file = folder.join("f");
        std::os::unix::fs::symlink(&target, &file).unwrap();
        write_private(&file, b"new").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "kept");
        assert_eq!(fs::read_to_string(&file).unwrap(), "new");
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&folder), mode(&file)), (0o700, 0o600));

        std::os::unix::fs::symlink(&folder, dir.path().join("link")).unwrap();
        assert!(is_real_folder(&folder));
        assert!(!is_real_folder(&dir.path().join("link")));
    }
}
