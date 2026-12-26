//! The environments the workstation knows: `environments.toml`, next to the matrix file, and the
//! host key confirmed for each of them. A file of the workstation. A remote orchestrator gets a list
//! of its own, with the environments the operator chose for it (`spillway orchestrator configure`).
//! The local environment is implicit: it is not listed.
//!
//! An entry is an SSH destination (a string, read by the weekly review only) or a table
//! `{ name, address, fingerprint }`, added by `spillway env add`, whose host key is checked at
//! every connection.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use spillway_routing::{default_path, plain};

/// The name of the environment `spillway-env` answers for without SSH.
pub const LOCAL: &str = "local";
const LIST_HEADER: &str = "# Environments of this workstation. Written by 'spillway env'.\n";
/// Tells the list of a remote orchestrator from the operator's own.
const COPY_HEADER: &str =
    "# Environments of this orchestrator. Written by 'spillway orchestrator configure'.\n";
const LIST_FILE: &str = "environments.toml";
const KEYS_FOLDER: &str = "known_hosts.d";
const MAX_LIST_BYTES: u64 = 64 * 1024;
const MAX_NAME_CHARS: usize = 63;
const MAX_ADDRESS_CHARS: usize = 255;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    pub name: String,
    pub address: String,
    pub fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// An SSH destination without a name: no host key has been confirmed here.
    Destination(String),
    Named(Named),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    environments: Vec<toml::Value>,
}

/// The folder of the client's configuration.
pub fn folder() -> Result<PathBuf, String> {
    let matrix = default_path(&|name| std::env::var_os(name))?;
    matrix
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "cannot find the configuration folder".into())
}

/// The file holding the confirmed host key of `name`.
pub fn key_file(folder: &Path, name: &str) -> PathBuf {
    folder.join(KEYS_FOLDER).join(name)
}

/// The name under which `ssh` looks the host key up, whatever the address resolves to.
pub fn key_alias(name: &str) -> String {
    format!("spillway-{name}")
}

pub fn check_name(name: &str) -> Result<(), String> {
    let good = !name.is_empty()
        && name.len() <= MAX_NAME_CHARS
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if !good {
        return Err(format!(
            "refused name '{}': lowercase letters, digits and '-' only, not starting with '-'",
            short(name)
        ));
    }
    if name == LOCAL {
        return Err(format!("'{LOCAL}' is this workstation: it is always known"));
    }
    Ok(())
}

/// `server` or `user@server`, `server` being a machine or a `Host` of `~/.ssh/config`, where the
/// user, a port or a key can be set. It is an argument of `ssh`, never given to a shell; what
/// could pass for an option is refused.
pub fn check_address(address: &str) -> Result<(), String> {
    let part = |s: &str| {
        !s.is_empty()
            && !s.starts_with('-')
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    };
    let good = address.len() <= MAX_ADDRESS_CHARS
        && match address.split_once('@') {
            Some((user, server)) => part(user) && part(server),
            None => part(address),
        };
    if good {
        Ok(())
    } else {
        Err(format!(
            "refused address '{}': expected server or user@server",
            short(address)
        ))
    }
}

/// The roles that can be asked of a remote environment: `sensei` is this workstation's.
pub fn check_roles(roles: &[&str]) -> Result<(), String> {
    let known = |r: &&str| matches!(*r, "dev" | "runner" | "orchestrator");
    if !roles.is_empty() && roles.iter().all(known) {
        Ok(())
    } else {
        Err("roles are dev, runner and orchestrator, one at least".into())
    }
}

fn short(text: &str) -> String {
    plain(&text.chars().take(40).collect::<String>())
}

fn entry(value: toml::Value) -> Result<Entry, String> {
    match value {
        toml::Value::String(destination) => Ok(Entry::Destination(destination)),
        toml::Value::Table(mut table) => {
            let mut take = |key: &str| match table.remove(key) {
                Some(toml::Value::String(text)) => Ok(text),
                _ => Err(format!("an environment needs a '{key}' text")),
            };
            let named = Named {
                name: take("name")?,
                address: take("address")?,
                fingerprint: take("fingerprint")?,
            };
            if !table.is_empty() {
                return Err("an environment has an unknown key".into());
            }
            check_name(&named.name)?;
            check_address(&named.address)?;
            Ok(Entry::Named(named))
        }
        _ => Err("an environment is a text or a table".into()),
    }
}

/// The entries of the list; a missing file is an empty list.
pub fn read(folder: &Path) -> Result<Vec<Entry>, String> {
    let path = folder.join(LIST_FILE);
    let shown = plain(&path.display().to_string());
    let cannot = |e: io::Error| format!("cannot read {shown}: {e}");
    // Checked before opening: opening a named pipe would block.
    let meta = match fs::metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(cannot(e)),
    };
    if !meta.is_file() || meta.len() > MAX_LIST_BYTES {
        return Err(format!("{shown} is not a file of a reasonable size"));
    }
    #[cfg(unix)]
    if std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o077 != 0 {
        return Err(format!(
            "{shown} is open to other accounts: run 'chmod 600' on it"
        ));
    }
    let text = fs::read_to_string(&path).map_err(cannot)?;
    let refused = |why: &str| format!("{shown} is refused: {why}");
    // The parser's message only, not the source line.
    let file: File = toml::from_str(&text).map_err(|e| refused(&plain(e.message())))?;
    let mut names = Vec::new();
    let mut entries = Vec::new();
    for value in file.environments {
        let entry = entry(value).map_err(|why| refused(&why))?;
        if let Entry::Named(named) = &entry {
            if names.contains(&named.name) {
                return Err(refused("a name is used twice"));
            }
            names.push(named.name.clone());
        }
        entries.push(entry);
    }
    Ok(entries)
}

fn render(header: &str, entries: &[Entry]) -> String {
    let text = |s: &str| toml::Value::String(s.into()).to_string();
    let mut out = format!("{header}environments = [\n");
    for entry in entries {
        match entry {
            Entry::Destination(destination) => out += &format!("  {},\n", text(destination)),
            Entry::Named(n) => {
                out += &format!(
                    "  {{ name = {}, address = {}, fingerprint = {} }},\n",
                    text(&n.name),
                    text(&n.address),
                    text(&n.fingerprint)
                );
            }
        }
    }
    out + "]\n"
}

/// Write `text` to a file of this account only, in one step.
pub fn write_private(path: &Path, text: &str) -> Result<(), String> {
    let cannot = |e: io::Error| format!("cannot write {}: {e}", plain(&path.display().to_string()));
    let parent = path.parent().ok_or("a file without a folder")?;
    fs::create_dir_all(parent).map_err(cannot)?;
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(format!(".{}.tmp", std::process::id()));
    let temporary = PathBuf::from(temporary);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options
        .open(&temporary)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .and_then(|()| fs::rename(&temporary, path));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written.map_err(cannot)
}

/// Change the list under a lock, so that two commands do not lose each other's entry.
pub fn update(
    folder: &Path,
    change: impl FnOnce(&mut Vec<Entry>) -> Result<(), String>,
) -> Result<(), String> {
    let cannot = |e: io::Error| format!("cannot lock the list of environments: {e}");
    fs::create_dir_all(folder).map_err(cannot)?;
    let lock = fs::OpenOptions::new()
        .create(true)
        // Windows only locks a file opened for reading or writing.
        .read(true)
        .append(true)
        .open(folder.join("environments.lock"))
        .map_err(cannot)?;
    lock.lock().map_err(cannot)?;
    let mut entries = read(folder)?;
    change(&mut entries)?;
    write_private(&folder.join(LIST_FILE), &render(LIST_HEADER, &entries))
}

/// The environments copied to this machine for its orchestrator. `None`: there is no list yet.
/// Refused if the list was written here, by hand or by `spillway env`.
pub fn read_copy(folder: &Path) -> Result<Option<Vec<Named>>, String> {
    let entries = read(folder)?;
    match fs::read_to_string(folder.join(LIST_FILE)) {
        Ok(text) if text.starts_with(COPY_HEADER) => Ok(Some(
            entries
                .into_iter()
                .filter_map(|entry| match entry {
                    Entry::Named(named) => Some(named),
                    Entry::Destination(_) => None,
                })
                .collect(),
        )),
        Ok(_) => Err("this machine has its own list of environments, which is kept".into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot read the list of environments: {e}")),
    }
}

/// Write the copy: only over a missing list or an earlier copy ([`read_copy`]).
pub fn write_copy(folder: &Path, list: &[Named]) -> Result<(), String> {
    read_copy(folder)?;
    let entries: Vec<Entry> = list.iter().cloned().map(Entry::Named).collect();
    write_private(&folder.join(LIST_FILE), &render(COPY_HEADER, &entries))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_addresses_are_strict() {
        for good in ["dev-server-1", "a"] {
            assert!(check_name(good).is_ok(), "{good}");
        }
        for bad in ["", "local", "-a", "A", "a b", "a/b", "..", &"a".repeat(64)] {
            assert!(check_name(bad).is_err(), "{bad:?}");
        }
        for good in ["agent@dev-server-1.example.com", "dev-server-1", "dev_1"] {
            assert!(check_address(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "-oProxyCommand=id",
            "--",
            "h x",
            "h:22",
            "ssh://h",
            "@h",
            "u@",
            "-u@h",
            "u@-h",
            "u@h x",
            "u@h:22",
            "a@b@c",
            "u@$(id)",
        ] {
            assert!(check_address(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn roles_are_those_of_a_remote_environment() {
        assert!(check_roles(&["dev", "runner", "orchestrator"]).is_ok());
        for bad in [&[][..], &["sensei"], &["dev", "root"], &[""]] {
            assert!(check_roles(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_list_is_read_back_as_written_and_keeps_bare_destinations() {
        let dir = tempfile::tempdir().unwrap();
        let entries = vec![
            Entry::Destination("old \"one\"".into()),
            Entry::Named(Named {
                name: "dev-1".into(),
                address: "agent@dev-1".into(),
                fingerprint: "SHA256:x".into(),
            }),
        ];
        update(dir.path(), |list| {
            list.clone_from(&entries);
            Ok(())
        })
        .unwrap();
        assert_eq!(read(dir.path()).unwrap(), entries);
    }

    #[test]
    fn a_copy_never_replaces_a_list_written_here() {
        let dir = tempfile::tempdir().unwrap();
        let named = Named {
            name: "dev-1".into(),
            address: "agent@dev-1".into(),
            fingerprint: "SHA256:x".into(),
        };
        assert_eq!(read_copy(dir.path()).unwrap(), None);
        write_copy(dir.path(), std::slice::from_ref(&named)).unwrap();
        assert_eq!(read_copy(dir.path()).unwrap(), Some(vec![named]));
        write_copy(dir.path(), &[]).unwrap();
        assert_eq!(read_copy(dir.path()).unwrap(), Some(vec![]));

        // `spillway env` makes it a list of this machine.
        update(dir.path(), |_| Ok(())).unwrap();
        let before = fs::read_to_string(dir.path().join(LIST_FILE)).unwrap();
        assert!(read_copy(dir.path()).is_err());
        assert!(write_copy(dir.path(), &[]).is_err());
        let after = fs::read_to_string(dir.path().join(LIST_FILE)).unwrap();
        assert_eq!(after, before);
    }
}
