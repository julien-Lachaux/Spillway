//! A throwaway home with fake programs on the `PATH`. It sets variables of the process: one test
//! per binary.

use std::fs;
use std::path::PathBuf;

use serde_json::Value;
use spillway_ui_commands::{App, SshFleet};

#[path = "../../../spillway-common/tests/support/executable.rs"]
mod executable;

pub struct Home(tempfile::TempDir);

impl Home {
    pub fn new() -> Self {
        let home = Self(tempfile::tempdir().unwrap());
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut folders = vec![home.path("bin")];
        folders.extend(std::env::split_paths(&path));
        std::env::set_var("PATH", std::env::join_paths(folders).unwrap());
        std::env::set_var("HOME", home.0.path());
        std::env::set_var("XDG_CONFIG_HOME", home.path("config"));
        std::env::set_var("XDG_STATE_HOME", home.path("state"));
        std::env::remove_var("SPILLWAY_GITHUB_CLIENT_ID");
        std::env::remove_var("SSH_AUTH_SOCK");
        home
    }

    pub fn app(&self) -> App<SshFleet> {
        let database = self.path("state/ui.sqlite");
        App::new(SshFleet, &database, &self.path("config/spillway")).unwrap()
    }

    pub fn path(&self, relative: &str) -> PathBuf {
        self.0.path().join(relative)
    }

    pub fn write(&self, relative: &str, text: &str) {
        let path = self.path(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    pub fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.path(relative)).unwrap_or_default()
    }

    pub fn program(&self, name: &str, body: &str) {
        let file = self.path(&format!("bin/{name}"));
        executable::write_executable(&file, &format!("#!/bin/sh\n{body}\n"));
    }
}

/// Run a command that must fail, and give its code and message.
pub fn refused(app: &App<SshFleet>, command: &str, args: Value) -> (String, String) {
    let error = app.dispatch(command, args).unwrap_err();
    (error.code, error.message)
}
