//! The settings of the interface, on the workstation only: `ui.toml`, next to the list of
//! environments.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use spillway::environments::write_private;
use spillway_ui_data::Thresholds;

use crate::CommandError;

const FILE: &str = "ui.toml";
const MAX_BYTES: u64 = 16 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Settings {
    /// The `g` then letter shortcuts (WCAG 2.1.4).
    pub shortcuts_enabled: bool,
    pub thresholds: Thresholds,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            shortcuts_enabled: true,
            thresholds: Thresholds::default(),
        }
    }
}

fn path(folder: &Path) -> PathBuf {
    folder.join(FILE)
}

fn refused(why: impl std::fmt::Display) -> CommandError {
    CommandError::new("local_data", format!("cannot use {FILE}: {why}"))
}

/// A missing file gives the defaults; an unreadable one is an error, never silently ignored.
pub(crate) fn load(folder: &Path) -> Result<Settings, CommandError> {
    let path = path(folder);
    match fs::metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Settings::default()),
        Err(e) => return Err(refused(e)),
        Ok(meta) if !meta.is_file() || meta.len() > MAX_BYTES => {
            return Err(refused("not a file of a reasonable size"))
        }
        Ok(_) => {}
    }
    let text = fs::read_to_string(path).map_err(refused)?;
    toml::from_str(&text).map_err(|e| refused(e.message()))
}

pub(crate) fn save(folder: &Path, settings: &Settings) -> Result<(), CommandError> {
    let text = toml::to_string(settings).map_err(refused)?;
    write_private(&path(folder), &text).map_err(refused)
}
