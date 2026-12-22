//! Deploy keys and SSH aliases, at the places `repo-add` uses: one key per repository, its alias
//! in `~/.ssh/config.d`, the host keys of the forges pinned. The private key is written by
//! `ssh-keygen` and never read here.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use spillway_common::envelope::{ContractError, ErrorCode};

use super::files::{private_folder, write_private};
use super::url::Source;
use crate::machine::{read_bounded, Machine};
use crate::process;

/// Host keys from the forges' documentation (ED25519), so the first connection cannot be
/// intercepted:
/// <https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/githubs-ssh-key-fingerprints>
/// <https://docs.gitlab.com/user/gitlab_com/>
const PINNED_HOST_KEYS: &str = "\
github.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl
gitlab.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAfuCHKVTjquxvt6CM6tdG4SLp1Btn/nOeHHE5UOzRdf
";
const KEYGEN_LIMIT: Duration = Duration::from_secs(30);
const MAX_PUBLIC_KEY_BYTES: u64 = 4096;
const MAX_CONFIG_BYTES: u64 = 1024 * 1024;

fn failure(message: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::RuntimeError, message)
}

fn io_failure(error: io::Error) -> ContractError {
    failure(format!("cannot set up SSH: {error}"))
}

pub struct Ssh<'a> {
    machine: &'a Machine,
    folder: PathBuf,
}

impl<'a> Ssh<'a> {
    pub fn new(machine: &'a Machine) -> Result<Self, ContractError> {
        let folder = machine
            .in_home(".ssh")
            .ok_or_else(|| failure("the home folder cannot be found"))?;
        // The paths go into SSH configuration files, where these have a meaning.
        let plain = folder.to_str().is_some_and(|f| {
            !f.chars()
                .any(|c| c.is_whitespace() || c.is_control() || "\"'%$*?[#\\".contains(c))
        });
        if !plain {
            return Err(failure(
                "the home folder has a name SSH cannot be configured with",
            ));
        }
        Ok(Self { machine, folder })
    }

    fn key(&self, alias: &str) -> PathBuf {
        self.folder.join("repos").join(alias)
    }

    fn public_file(&self, alias: &str) -> PathBuf {
        self.folder.join("repos").join(format!("{alias}.pub"))
    }

    fn alias_file(&self, alias: &str) -> PathBuf {
        self.folder.join("config.d").join(format!("{alias}.conf"))
    }

    pub fn has_key(&self, alias: &str) -> bool {
        fs::symlink_metadata(self.key(alias)).is_ok()
    }

    /// The public key line: its comment names the repository.
    pub fn public_key(&self, alias: &str) -> Option<String> {
        let bytes = read_bounded(&self.public_file(alias), MAX_PUBLIC_KEY_BYTES).ok()?;
        let line = String::from_utf8(bytes).ok()?.trim().to_string();
        // Never anything but a public key, whatever was put at that place.
        (line.starts_with("ssh-ed25519 ") && !line.chars().any(char::is_control)).then_some(line)
    }

    /// Two paths can give one alias (`a/b-c`, `a-b/c`): they must not share a key.
    pub fn check_owner(&self, source: &Source) -> Result<(), ContractError> {
        let Some(line) = self.public_key(&source.alias()) else {
            return Ok(());
        };
        let comment = line.rsplit(' ').next().unwrap_or_default();
        let owner = format!("{}/{}", source.forge.host(), source.path);
        let other = comment.contains('/') && !comment.eq_ignore_ascii_case(&owner);
        if other {
            return Err(ContractError::new(
                ErrorCode::UnsupportedUrl,
                format!(
                    "the SSH alias {} already belongs to another repository ({comment})",
                    source.alias()
                ),
            ));
        }
        Ok(())
    }

    /// Folders, pinned host keys, the alias of the repository and the `Include` of the aliases.
    pub fn configure(&self, source: &Source) -> Result<(), ContractError> {
        let aliases = self.folder.join("config.d");
        for folder in [&self.folder, &self.folder.join("repos"), &aliases] {
            private_folder(folder).map_err(io_failure)?;
        }
        let known_hosts = self.folder.join("known_hosts.forges");
        write_private(&known_hosts, PINNED_HOST_KEYS.as_bytes()).map_err(io_failure)?;

        let alias = source.alias();
        let text = format!(
            "# Managed by spillway-env.\n\
             Host {alias}\n    \
             HostName {}\n    \
             User git\n    \
             IdentityFile {}\n    \
             IdentitiesOnly yes\n    \
             UserKnownHostsFile {}\n    \
             StrictHostKeyChecking yes\n    \
             HostKeyAlgorithms ssh-ed25519\n",
            source.forge.host(),
            self.key(&alias).display(),
            known_hosts.display(),
        );
        write_private(&self.alias_file(&alias), text.as_bytes()).map_err(io_failure)?;

        // The include must come first to apply to every host.
        let config = self.folder.join("config");
        let include = format!("Include {}/*.conf", aliases.display());
        let current = match read_bounded(&config, MAX_CONFIG_BYTES) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(io_failure(e)),
        };
        if !current
            .split(|b| *b == b'\n')
            .any(|l| l == include.as_bytes())
        {
            let mut text = format!("{include}\n").into_bytes();
            text.extend(current);
            write_private(&config, &text).map_err(io_failure)?;
        }
        Ok(())
    }

    async fn keygen(&self, args: &[&str]) -> Result<String, ContractError> {
        let program = self
            .machine
            .program("ssh-keygen")
            .ok_or_else(|| failure("ssh-keygen is not installed"))?;
        let done = process::run(self.machine, &program, args, KEYGEN_LIMIT)
            .await
            .map_err(|why| failure(format!("ssh-keygen: {why}")))?;
        if done.code != Some(0) {
            return Err(failure("ssh-keygen failed"));
        }
        Ok(done.stdout)
    }

    /// A new key pair in place of the current one, if any. The current one stays until the new
    /// one is complete.
    pub async fn create_key(&self, source: &Source, title: &str) -> Result<(), ContractError> {
        let alias = source.alias();
        let new = self.key(&format!("{alias}.new"));
        let new_public = self.public_file(&format!("{alias}.new"));
        for file in [&new, &new_public] {
            let _ = fs::remove_file(file);
        }
        let comment = format!("{title} {}/{}", source.forge.host(), source.path);
        let file = new.to_string_lossy();
        // No passphrase: agents use the key.
        let args = ["-q", "-t", "ed25519", "-N", "", "-C", &comment, "-f", &file];
        self.keygen(&args).await?;
        fs::rename(&new, self.key(&alias))
            .and_then(|()| fs::rename(&new_public, self.public_file(&alias)))
            .map_err(io_failure)
    }

    /// `SHA256:...`, when there is a key.
    pub async fn fingerprint(&self, alias: &str) -> Option<String> {
        self.public_key(alias)?;
        let file = self.public_file(alias);
        let output = self.keygen(&["-l", "-f", file.to_str()?]).await.ok()?;
        let word = output.split_whitespace().nth(1)?;
        let plain = |c: char| c.is_ascii_alphanumeric() || ":+/=".contains(c);
        (word.starts_with("SHA256:") && word.len() <= 80 && word.chars().all(plain))
            .then(|| word.to_string())
    }

    pub fn remove(&self, alias: &str) -> Result<(), ContractError> {
        for file in [
            self.key(alias),
            self.public_file(alias),
            self.alias_file(alias),
        ] {
            match fs::remove_file(file) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(io_failure(e)),
                _ => {}
            }
        }
        Ok(())
    }
}
