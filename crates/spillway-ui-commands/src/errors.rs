//! The failures of the commands, kept on the workstation: what the view shows is gone once it is
//! closed. A line holds the command, the code and the message, never the arguments.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::app::lock;
use crate::CommandError;

/// Past this size the file becomes the previous one, and the one before is erased.
const MAX_BYTES: u64 = 1024 * 1024;
const MAX_MESSAGE: usize = 2000;

pub(crate) struct ErrorLog {
    file: Mutex<PathBuf>,
}

impl ErrorLog {
    pub fn beside(database: &Path) -> Self {
        Self {
            file: Mutex::new(database.with_file_name("errors.log")),
        }
    }

    /// Never fails: a command does not fail twice. The text of an error has no line break.
    pub fn keep(&self, command: &str, error: &CommandError) {
        let at = jiff::Timestamp::now().strftime("%Y-%m-%dT%H:%M:%SZ");
        // An unknown command is text of the caller.
        let command: String = spillway_routing::plain(command).chars().take(40).collect();
        let message: String = error.message.chars().take(MAX_MESSAGE).collect();
        let line = format!("{at} {command} {}: {message}\n", error.code);
        let file = lock(&self.file);
        if fs::metadata(&*file).is_ok_and(|m| m.len() > MAX_BYTES) {
            let _ = fs::rename(&*file, file.with_extension("log.1"));
        }
        let mut options = File::options();
        options.create(true).append(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let _ = options
            .open(&*file)
            .and_then(|mut f| f.write_all(line.as_bytes()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_is_one_line_and_the_file_stays_small() {
        let dir = tempfile::tempdir().unwrap();
        let log = ErrorLog::beside(&dir.path().join("ui.sqlite"));
        let file = dir.path().join("errors.log");
        log.keep("project_step", &CommandError::new("failed", "one\ntwo"));
        let text = fs::read_to_string(&file).unwrap();
        assert!(
            text.ends_with("Z project_step failed: one\\ntwo\n"),
            "{text}"
        );
        assert_eq!(text.lines().count(), 1);

        fs::write(&file, vec![b'x'; MAX_BYTES as usize + 1]).unwrap();
        log.keep(
            "project_step",
            &CommandError::new("failed", "a".repeat(9000)),
        );
        assert!(fs::metadata(&file).unwrap().len() < 3000);
        assert!(dir.path().join("errors.log.1").exists());
    }

    #[test]
    fn a_log_that_cannot_be_written_changes_nothing() {
        let log = ErrorLog::beside(Path::new("/nonexistent/ui.sqlite"));
        log.keep("project_step", &CommandError::new("failed", "one"));
    }
}
