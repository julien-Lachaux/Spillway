//! Writing into a project: each file whole or not at all, never through a symbolic link, and
//! everything undone when one write fails.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::output::Problem;

/// One file to write, or to remove when `content` is `None`. `path` was already checked.
pub struct Change {
    pub path: String,
    pub content: Option<Vec<u8>>,
    pub executable: bool,
}

/// A file as it was: content and permissions, or nothing.
type Before = (PathBuf, Option<(Vec<u8>, fs::Permissions)>);

/// What was there before, to put it back.
#[derive(Default)]
pub struct Undo {
    files: Vec<Before>,
    folders: Vec<PathBuf>,
}

impl Undo {
    pub fn restore(self) {
        for (file, old) in self.files.into_iter().rev() {
            let _ = match old {
                None => fs::remove_file(&file),
                Some((content, mode)) => {
                    fs::write(&file, content).and_then(|()| fs::set_permissions(&file, mode))
                }
            };
        }
        for folder in self.folders.into_iter().rev() {
            let _ = fs::remove_dir(folder);
        }
    }
}

/// Apply every change, or none.
pub fn apply(root: &Path, changes: &[Change]) -> Result<Undo, Problem> {
    let mut undo = Undo::default();
    for change in changes {
        if let Err(e) = one(root, change, &mut undo) {
            undo.restore();
            return Err(Problem::io(
                &change.path,
                format!("cannot write the file: {e}."),
            ));
        }
    }
    Ok(undo)
}

fn one(root: &Path, change: &Change, undo: &mut Undo) -> io::Result<()> {
    let mut file = root.to_path_buf();
    let mut parts = change.path.split('/').peekable();
    while let Some(part) = parts.next() {
        file.push(part);
        if parts.peek().is_none() {
            break;
        }
        match fs::symlink_metadata(&file) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return Err(io::Error::other("a folder on the way is not a real folder")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(&file)?;
                undo.folders.push(file.clone());
            }
            Err(e) => return Err(e),
        }
    }
    let old = match fs::symlink_metadata(&file) {
        Ok(m) if m.is_file() => Some((fs::read(&file)?, m.permissions())),
        Ok(_) => return Err(io::Error::other("it is not a regular file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    match &change.content {
        None => fs::remove_file(&file)?,
        Some(content) => write(&file, content, change.executable)?,
    }
    undo.files.push((file, old));
    Ok(())
}

fn write(file: &Path, content: &[u8], executable: bool) -> io::Result<()> {
    let folder = file.parent().expect("a file is in a folder");
    let tmp = folder.join(format!(".spillway-{}.tmp", std::process::id()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, if executable { 0o777 } else { 0o666 });
    #[cfg(not(unix))]
    let _ = executable;
    let written = (|| {
        let mut out = options.open(&tmp)?;
        out.write_all(content)?;
        out.sync_all()?;
        drop(out);
        fs::rename(&tmp, file)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

/// Whether the file can be run; always true where there is no such permission.
pub fn is_executable(file: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(file).is_ok_and(|m| m.permissions().mode() & 0o100 != 0)
    }
    #[cfg(not(unix))]
    {
        let _ = file;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str, content: Option<&str>) -> Change {
        Change {
            path: path.into(),
            content: content.map(|c| c.into()),
            executable: false,
        }
    }

    #[test]
    fn a_failure_undoes_what_was_done() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("kept"), "old").unwrap();
        fs::write(root.join("gone"), "old").unwrap();
        fs::create_dir(root.join("folder")).unwrap();
        let changes = [
            change("new/deep/file", Some("x")),
            change("kept", Some("new")),
            change("gone", None),
            change("folder", Some("x")),
        ];
        assert_eq!(apply(root, &changes).err().unwrap().code, "io_error");
        assert_eq!(fs::read_to_string(root.join("kept")).unwrap(), "old");
        assert_eq!(fs::read_to_string(root.join("gone")).unwrap(), "old");
        assert!(!root.join("new").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_folder_is_not_written_through() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("d")).unwrap();
        assert!(apply(dir.path(), &[change("d/f", Some("x"))]).is_err());
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }
}
