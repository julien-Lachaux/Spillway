//! `sandbox.toml`: the folders of programs outside `/usr` that the operator gives to every sandbox of
//! this environment, read-only. It is beside the settings: on a remote environment, in a folder of
//! root. A project cannot add one.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use spillway_common::environment::Kind;

use super::Mount;
use crate::machine::{read_bounded, Machine, SEARCH_PATH};
use crate::projects;

const REMOTE_LIST: &str = "etc/spillway/sandbox.toml";
const LOCAL_LIST: &str = ".config/spillway/sandbox.toml";
const MAX_LIST_BYTES: u64 = 64 * 1024;
const MAX_FOLDERS: usize = 50;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct List {
    folders: Vec<PathBuf>,
    path: Vec<PathBuf>,
    env: BTreeMap<String, String>,
}

/// The list, checked.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Tools {
    pub mounts: Vec<Mount>,
    /// `PATH` in the sandbox.
    pub path: String,
    pub env: BTreeMap<String, String>,
}

impl Tools {
    /// `projects` is the folder of the projects. An error is for the operator.
    pub fn load(machine: &Machine, kind: Kind, projects: &Path) -> Result<Self, String> {
        let file = match kind {
            Kind::Remote => Some(machine.path(REMOTE_LIST)),
            Kind::Local => machine.in_home(LOCAL_LIST),
        };
        let list = match file {
            None => List::default(),
            Some(file) => {
                let wrong = |why: &str| format!("cannot use {}: {why}", file.display());
                match read_bounded(&file, MAX_LIST_BYTES) {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => List::default(),
                    Err(e) => return Err(wrong(&e.to_string())),
                    Ok(bytes) => std::str::from_utf8(&bytes)
                        .ok()
                        .and_then(|text| toml::from_str(text).ok())
                        .ok_or_else(|| wrong("not the expected TOML (folders, path, env)"))?,
                }
            }
        };
        Self::new(machine, projects, list).map_err(|why| format!("sandbox.toml: {why}"))
    }

    fn new(machine: &Machine, projects: &Path, list: List) -> Result<Self, String> {
        if list.folders.len() > MAX_FOLDERS {
            return Err(format!("more than {MAX_FOLDERS} folders"));
        }
        let mut mounts = Vec::new();
        for folder in &list.folders {
            let refused = |why: &str| format!("{} {why}", folder.display());
            if !folder.is_absolute() || folder.to_str().is_none() {
                return Err(refused("is not an absolute path"));
            }
            // Links are followed: what counts is what is mounted.
            let found = std::fs::canonicalize(folder).map_err(|_| refused("is not there"))?;
            if !found.is_dir() {
                return Err(refused("is not a folder"));
            }
            if projects::holds_more(machine, projects, &found) {
                return Err(refused(
                    "holds more than programs: name the folder of the programs themselves",
                ));
            }
            // At the path that programs were installed with, which may be a link.
            mounts.push(Mount::read_only(found, folder));
        }
        let mut path = String::new();
        for folder in &list.path {
            let listed = list.folders.iter().any(|f| folder.starts_with(f));
            let text = folder.to_str().filter(|t| !t.contains(':'));
            let plain = folder
                .components()
                .all(|c| !matches!(c, std::path::Component::ParentDir));
            let (true, true, Some(text)) = (listed, plain, text) else {
                return Err(format!(
                    "path: {} is not in one of the folders",
                    folder.display()
                ));
            };
            path.push_str(text);
            path.push(':');
        }
        path.push_str(SEARCH_PATH);
        for (name, value) in &list.env {
            let valid = name.starts_with(|c: char| c.is_ascii_uppercase())
                && name
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
            let ours = name.starts_with("SPILLWAY_")
                || name.starts_with("LD_")
                || [
                    "HOME",
                    "PATH",
                    "HTTPS_PROXY",
                    "HTTP_PROXY",
                    "ALL_PROXY",
                    "NO_PROXY",
                ]
                .contains(&name.as_str());
            if !valid || ours || value.contains('\0') {
                return Err(format!("env: {name} cannot be set here"));
            }
        }
        Ok(Self {
            mounts,
            path,
            env: list.env,
        })
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn load(list: &str) -> (tempfile::TempDir, Result<Tools, String>) {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        let machine = Machine {
            root: base.clone(),
            home: Some(base.join("home/me")),
            programs: None,
            uid: Some(1000),
            session: None,
        };
        for folder in [
            "etc/spillway",
            "projects/demo/repo",
            "home/me/.ssh",
            "home/me/.config/spillway",
            "tools/node/bin",
        ] {
            std::fs::create_dir_all(base.join(folder)).unwrap();
        }
        std::os::unix::fs::symlink(base.join("tools/node"), base.join("tools/current")).unwrap();
        std::os::unix::fs::symlink("/", base.join("tools/all")).unwrap();
        let list = list.replace("BASE", &base.display().to_string());
        std::fs::write(base.join(REMOTE_LIST), list).unwrap();
        let tools = Tools::load(&machine, Kind::Remote, &base.join("projects"));
        (dir, tools)
    }

    #[test]
    fn the_listed_folders_are_mounted_where_they_are() {
        let (dir, tools) = load(
            "folders = [\"BASE/tools/current\"]\npath = [\"BASE/tools/current/bin\"]\n\
             env = { NODE_OPTIONS = \"--no-warnings\" }\n",
        );
        let base = dir.path().canonicalize().unwrap();
        let tools = tools.unwrap();
        assert_eq!(
            tools.mounts,
            [Mount::read_only(
                base.join("tools/node"),
                base.join("tools/current")
            )]
        );
        let bin = base.join("tools/current/bin");
        assert_eq!(tools.path, format!("{}:{SEARCH_PATH}", bin.display()));
        assert_eq!(tools.env["NODE_OPTIONS"], "--no-warnings");

        let none = load("").1.unwrap();
        assert_eq!((none.mounts.len(), none.path.as_str()), (0, SEARCH_PATH));
    }

    #[test]
    fn a_folder_that_holds_more_than_programs_is_refused() {
        for bad in [
            "folders = [\"/\"]",
            "folders = [\"/etc\"]",
            "folders = [\"/etc/ssl\"]",
            "folders = [\"/run\"]",
            "folders = [\"/opt\"]",
            "folders = [\"tools\"]",
            "folders = [\"/not/there\"]",
            "folders = [\"/bin/sh\"]",
            "folders = [\"BASE\"]",
            "folders = [\"BASE/tools/all\"]",
            "folders = [\"BASE/projects\"]",
            "folders = [\"BASE/projects/demo\"]",
            "folders = [\"BASE/home/me\"]",
            "folders = [\"BASE/home/me/.ssh\"]",
            "folders = [\"BASE/home/me/.config/spillway\"]",
            "path = [\"BASE/tools/node/bin\"]",
            "folders = [\"BASE/tools/node\"]\npath = [\"BASE/tools/node/../all\"]",
            "env = { PATH = \"/x\" }",
            "env = { HTTPS_PROXY = \"\" }",
            "env = { LD_PRELOAD = \"/x\" }",
            "env = { SPILLWAY_MODEL = \"x\" }",
            "folder = []",
            "folders = 3",
        ] {
            let error = load(bad).1.expect_err(bad);
            assert!(error.contains("sandbox.toml"), "{error}");
        }
    }
}
