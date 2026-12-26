//! Adding an environment: the host key the machine presents is recorded aside, and pinned only
//! once its fingerprint is confirmed.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

use spillway_common::envelope::VersionInfo;
use spillway_routing::plain;

use crate::client;
use crate::environments::{self, Entry, Named};
use crate::failure::{failed, of, usage, Failure};
use crate::transport::{Pin, Target};

/// What a machine presents before it is added.
pub struct Offered {
    pub fingerprint: String,
    pub version: VersionInfo,
}

/// The fingerprint of the one key of a known hosts file.
fn fingerprint(file: &Path) -> Option<String> {
    let mut command = Command::new("ssh-keygen");
    // From the desktop application, no console window.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    let output = command.arg("-l").arg("-f").arg(file).output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    let mut lines = text.lines();
    let found = lines.next()?.split_whitespace().nth(1)?;
    (output.status.success() && lines.next().is_none() && found.starts_with("SHA256:"))
        .then(|| plain(found))
}

fn taken(name: &str) -> Failure {
    Failure {
        code: "name_taken".into(),
        ..failed(format!("an environment named '{name}' is already known"))
    }
}

fn is_taken(list: &[Entry], name: &str) -> bool {
    list.iter()
        .any(|e| matches!(e, Entry::Named(n) if n.name == name))
}

/// A host key recorded but not confirmed: erased when dropped.
struct Aside(PathBuf);

impl Drop for Aside {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Connect to the machine and record the key it presents, in a file of this call only.
fn learn(folder: &Path, name: &str, address: &str) -> Result<(Aside, Offered), Failure> {
    static CALLS: AtomicU32 = AtomicU32::new(0);
    environments::check_name(name).map_err(usage)?;
    environments::check_address(address).map_err(usage)?;
    if is_taken(&environments::read(folder).map_err(failed)?, name) {
        return Err(taken(name));
    }
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let file = environments::key_file(folder, name);
    let aside = Aside(file.with_file_name(format!(".{name}.{}.{call}", std::process::id())));
    environments::write_private(&aside.0, "").map_err(failed)?;
    let target = Target::Remote {
        address: address.into(),
        pin: Pin {
            name: name.into(),
            file: aside.0.clone(),
            learn: true,
        },
        key: None,
    };
    let version = client::version_of(&target).map_err(|p| of(name, &p))?;
    let fingerprint = fingerprint(&aside.0)
        .ok_or_else(|| failed("cannot read the host key of the machine: nothing was added"))?;
    let offered = Offered {
        fingerprint,
        version,
    };
    Ok((aside, offered))
}

/// The test of the connection: what the machine presents, and nothing kept.
pub fn probe(folder: &Path, name: &str, address: &str) -> Result<Offered, Failure> {
    learn(folder, name, address).map(|(_, offered)| offered)
}

/// Add the environment if `confirm` accepts the fingerprint of the key that gets pinned.
pub fn add(
    folder: &Path,
    name: &str,
    address: &str,
    confirm: impl FnOnce(&str) -> Result<(), Failure>,
) -> Result<(Named, VersionInfo), Failure> {
    let (aside, offered) = learn(folder, name, address)?;
    confirm(&offered.fingerprint)?;
    let named = Named {
        name: name.into(),
        address: address.into(),
        fingerprint: offered.fingerprint,
    };
    let mut raced = false;
    environments::update(folder, |list| {
        if is_taken(list, name) {
            raced = true;
            return Err(String::new());
        }
        std::fs::rename(&aside.0, environments::key_file(folder, name))
            .map_err(|e| format!("cannot keep the key: {e}"))?;
        // The same destination without a name is now this entry.
        list.retain(|e| !matches!(e, Entry::Destination(d) if d == address));
        list.push(Entry::Named(named.clone()));
        Ok(())
    })
    .map_err(|why| if raced { taken(name) } else { failed(why) })?;
    client::forget(name);
    Ok((named, offered.version))
}
