//! The SSH key of this account, which `git` shows to GitHub: created here when there is none, and
//! opened with its passphrase, once until the application ends.
//!
//! The passphrase stays in the memory of the application ([`crate::askpass`]). An existing file is
//! never replaced nor changed, and no private key is ever read here: OpenSSH does it.

use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use spillway_routing::plain;

use crate::askpass::{self, Asker, Channel};
use crate::checks;
use crate::failure::{coded, failed, usage, Failure};
use crate::operator::Passphrase;
use crate::programs;

/// The key created here, in the `.ssh` of the account: one that `ssh` looks for by itself.
const NAME: &str = "id_ed25519";
/// Where `ssh` looks when it does not say.
const USUAL: [&str; 3] = [NAME, "id_ecdsa", "id_rsa"];
/// The account and the machine would be there otherwise, and shown to GitHub.
const COMMENT: &str = "spillway";
pub const MIN_PASSPHRASE_CHARS: usize = 12;

/// The passphrases given since the application started, each for one key.
static OPENED: Mutex<Vec<(PathBuf, Arc<Passphrase>)>> = Mutex::new(Vec::new());
/// The last key that GitHub accepted and whose passphrase was missing.
static LOCKED: Mutex<Option<PathBuf>> = Mutex::new(None);

fn lock<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

fn hold(file: &Path, passphrase: Arc<Passphrase>) {
    let mut opened = lock(&OPENED);
    opened.retain(|(known, _)| known != file);
    opened.push((file.to_path_buf(), passphrase));
}

fn about(code: &str, file: &Path, message: &str) -> Failure {
    let file = plain(&file.display().to_string());
    Failure {
        subject: Some(file.clone()),
        ..coded(code, format!("{file}: {message}"))
    }
}

/// The failure that asks for the passphrase of `key`.
pub fn is_locked(key: &Path) -> Failure {
    about(
        "git_key_locked",
        key,
        "GitHub knows this key, but its passphrase is needed",
    )
}

/// Run `git` through `work`, which gives the number of the process once it is started. In the
/// application, `ssh` gets the passphrases that were given; the second answer is the key whose
/// passphrase it asked for in vain. The command line has a terminal, where `ssh` asks by itself.
pub(crate) fn with_git<T>(
    mut command: Command,
    work: impl FnOnce(Command, &dyn Fn(u32)) -> T,
) -> (T, Option<PathBuf>) {
    let ssh = askpass::openssh("ssh");
    let channel = programs::is_the_application()
        .then(|| askpass::usable(&ssh).ok())
        .flatten()
        .and_then(|()| Channel::open().ok());
    let Some(channel) = channel else {
        return (work(command, &|_| {}), None);
    };
    // The one of Git for Windows cannot ask here. A choice of the operator stays.
    if cfg!(windows) && std::env::var_os("GIT_SSH").is_none() {
        command.env("GIT_SSH", &ssh);
    }
    let opened = lock(&OPENED).clone();
    let mut given = vec![false; opened.len()];
    let mut in_vain = None;
    let done = channel.answering(
        command,
        Asker::Below,
        |asked| {
            let asked = askpass::asked_key(asked)?;
            let known = opened
                .iter()
                .position(|(file, _)| askpass::is_asked(file, asked));
            if let Some(at) = known {
                // Asked again: the key was changed since.
                if !std::mem::replace(&mut given[at], true) {
                    return Some(&*opened[at].1);
                }
            }
            in_vain = Some(asked.to_string());
            None
        },
        work,
    );
    let in_vain = in_vain.map(|asked| {
        // The question cuts a long name.
        let known = files().into_iter().find(|f| askpass::is_asked(f, &asked));
        let key = known.unwrap_or_else(|| asked.into());
        *lock(&LOCKED) = Some(key.clone());
        key
    });
    (done, in_vain)
}

fn folder() -> Result<PathBuf, Failure> {
    std::env::home_dir()
        .filter(|home| home.is_absolute())
        .map(|home| home.join(".ssh"))
        .ok_or_else(|| failed("cannot find the home folder"))
}

/// The private keys that `ssh` would show to GitHub, whether they exist or not.
fn files() -> Vec<PathBuf> {
    let Ok(folder) = folder() else {
        return Vec::new();
    };
    let mut command = Command::new(askpass::openssh("ssh"));
    programs::quiet(&mut command);
    let said = command
        .args(["-G", "--", "git@github.com"])
        .stdin(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let mut files = files_in(&said, &folder);
    files.extend(USUAL.map(|name| folder.join(name)));
    files
}

/// The `identityfile` lines of `ssh -G`.
fn files_in(said: &str, folder: &Path) -> Vec<PathBuf> {
    said.lines()
        .filter_map(|line| line.trim_end().strip_prefix("identityfile "))
        .filter_map(|file| match file.strip_prefix("~/") {
            Some(file) => Some(folder.parent()?.join(file)),
            None => Some(PathBuf::from(file)),
        })
        .filter(|file| file.is_absolute())
        .collect()
}

fn public_of(file: &Path) -> PathBuf {
    let mut public = file.as_os_str().to_owned();
    public.push(".pub");
    public.into()
}

/// Anything there, a broken link included.
fn is_there(file: &Path) -> bool {
    file.symlink_metadata().is_ok()
}

/// What this workstation lacks, when GitHub refuses it. `None`: it has a key to show.
pub(crate) fn missing() -> Option<Failure> {
    lacking(&files()).filter(|_| !agent_has_a_key())
}

fn lacking(files: &[PathBuf]) -> Option<Failure> {
    if files.iter().any(|file| is_there(&public_of(file))) {
        return None;
    }
    Some(match files.iter().find(|file| is_there(file)) {
        Some(file) => about("git_key_no_public", file, "its public key is missing"),
        None => coded("git_key_missing", "this account has no SSH key"),
    })
}

fn agent_has_a_key() -> bool {
    let mut command = Command::new(askpass::openssh("ssh-add"));
    programs::quiet(&mut command);
    command
        .arg("-l")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Run `ssh-keygen`, which gets `passphrase` for each of its questions; how many it had comes with
/// what it said.
fn keygen(
    arguments: &[&str],
    file: &Path,
    passphrase: Option<&Passphrase>,
) -> Result<(Output, u32), Failure> {
    let program = askpass::openssh("ssh-keygen");
    let mut command = Command::new(&program);
    programs::quiet(&mut command);
    command
        .args(arguments)
        .arg("-f")
        .arg(file)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let run = |mut command: Command, started: &dyn Fn(u32)| {
        let child = command.spawn()?;
        started(child.id());
        child.wait_with_output()
    };
    let mut questions = 0;
    // It comes with `ssh`, which says its version.
    let output = match askpass::usable(&askpass::openssh("ssh")) {
        Ok(()) => {
            let channel = Channel::open()
                .map_err(|e| failed(format!("cannot prepare the passphrase: {e}")))?;
            let reply = |_: &[u8]| {
                questions += 1;
                passphrase
            };
            channel.answering(command, Asker::Started, reply, run)
        }
        Err(why) if passphrase.is_some() => return Err(coded("key_no_passphrase", why)),
        Err(_) => {
            command.env("SSH_ASKPASS_REQUIRE", "never");
            run(command, &|_| {})
        }
    };
    let output = output.map_err(|e| failed(format!("cannot run ssh-keygen: {e}")))?;
    Ok((output, questions))
}

fn last_words(output: &Output) -> String {
    let said = String::from_utf8_lossy(&output.stderr);
    let last = said.lines().rfind(|line| !line.trim().is_empty());
    plain(last.unwrap_or("no message"))
}

/// A folder for the new key only, next to its place so that it can be linked there. Removed with
/// what it holds.
struct Making(PathBuf);

impl Making {
    fn new(folder: &Path) -> io::Result<Self> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            ".spillway-new-key-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        );
        let making = folder.join(name);
        private_folder(&making, false)?;
        Ok(Self(making))
    }
}

impl Drop for Making {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn private_folder(folder: &Path, may_exist: bool) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(may_exist);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)
}

/// Create the key of this account, and give its public half. Without a passphrase, any program of
/// the account can use it.
pub fn create(passphrase: Option<Passphrase>) -> Result<String, Failure> {
    create_in(&folder()?, passphrase)
}

fn create_in(folder: &Path, passphrase: Option<Passphrase>) -> Result<String, Failure> {
    if passphrase
        .as_ref()
        .is_some_and(|p| p.chars() < MIN_PASSPHRASE_CHARS)
    {
        return Err(usage(format!(
            "the passphrase takes at least {MIN_PASSPHRASE_CHARS} characters"
        )));
    }
    let file = folder.join(NAME);
    let public = public_of(&file);
    let exists = || about("key_exists", &file, "this file exists: it is not replaced");
    if is_there(&file) || is_there(&public) {
        return Err(exists());
    }
    let unwritten = |e: io::Error| {
        if e.kind() == ErrorKind::AlreadyExists {
            return exists();
        }
        about(
            "key_not_written",
            folder,
            &format!("cannot write here: {e}"),
        )
    };
    private_folder(folder, true).map_err(unwritten)?;
    let making = Making::new(folder).map_err(unwritten)?;
    let new = making.0.join(NAME);
    let mut arguments = vec!["-q", "-t", "ed25519", "-C", COMMENT];
    if passphrase.is_none() {
        arguments.extend(["-N", ""]);
    }
    let (output, _) = keygen(&arguments, &new, passphrase.as_ref())?;
    if !output.status.success() {
        return Err(failed(format!(
            "ssh-keygen cannot create the key: {}",
            last_words(&output)
        )));
    }
    // Had it not got the passphrase, `ssh-keygen` would have made a key without one.
    let (opened, _) = keygen(&["-y", "-P", ""], &new, None)?;
    if opened.status.success() != passphrase.is_none() {
        return Err(failed(
            "ssh-keygen did not use the passphrase: no key is kept",
        ));
    }
    let text = fs::read_to_string(public_of(&new)).map_err(unwritten)?;
    let line = checks::public_line(&text)
        .ok_or_else(|| failed("ssh-keygen gave an unexpected public key"))?;
    // Unlike a renaming, a link never replaces a file that appeared meanwhile.
    fs::hard_link(&new, &file).map_err(unwritten)?;
    if let Err(e) = fs::hard_link(public_of(&new), &public) {
        // Its own link, made just above: the key was given to nobody.
        let _ = fs::remove_file(&file);
        return Err(unwritten(e));
    }
    if let Some(passphrase) = passphrase {
        hold(&file, Arc::new(passphrase));
    }
    Ok(line)
}

/// The public half of `file`, from OpenSSH. The passphrase is kept if the key needs it.
fn opened(file: &Path, passphrase: Option<Passphrase>) -> Result<String, Failure> {
    let (output, questions) = keygen(&["-y"], file, passphrase.as_ref())?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        return Err(if questions > 0 && said.contains("incorrect passphrase") {
            about("key_passphrase", file, "this passphrase does not open it")
        } else {
            failed(format!(
                "ssh-keygen cannot read the key: {}",
                last_words(&output)
            ))
        });
    }
    if let Some(passphrase) = passphrase.filter(|_| questions > 0) {
        hold(file, Arc::new(passphrase));
    }
    checks::public_line(&String::from_utf8_lossy(&output.stdout))
        .ok_or_else(|| failed("ssh-keygen gave an unexpected public key"))
}

/// Keep the passphrase of the key that GitHub accepted, until the application ends.
pub fn open(passphrase: Passphrase) -> Result<(), Failure> {
    let file = lock(&LOCKED).clone();
    let file = file.ok_or_else(|| usage("no key waits for its passphrase"))?;
    opened(&file, Some(passphrase)).map(drop)
}

/// Write the public key that is missing next to a private key, and give it.
pub fn recover(passphrase: Option<Passphrase>) -> Result<String, Failure> {
    recover_in(&files(), passphrase)
}

fn recover_in(files: &[PathBuf], passphrase: Option<Passphrase>) -> Result<String, Failure> {
    let file = files
        .iter()
        .find(|file| is_there(file) && !is_there(&public_of(file)))
        .ok_or_else(|| usage("no private key lacks its public key"))?;
    let line = opened(file, passphrase)?;
    let public = public_of(file);
    fs::File::options()
        .write(true)
        .create_new(true)
        .open(&public)
        .and_then(|mut to| to.write_all(format!("{line}\n").as_bytes()))
        .map_err(|e| about("key_not_written", &public, &format!("cannot write it: {e}")))?;
    Ok(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code<T>(done: Result<T, Failure>) -> String {
        done.err().map(|f| f.code).unwrap_or_default()
    }

    #[test]
    fn a_file_that_exists_is_never_replaced() {
        let home = tempfile::tempdir().unwrap();
        for name in ["id_ed25519", "id_ed25519.pub"] {
            let file = home.path().join(name);
            fs::write(&file, "mine").unwrap();
            assert_eq!(code(create_in(home.path(), None)), "key_exists");
            assert_eq!(fs::read_to_string(&file).unwrap(), "mine");
            fs::remove_file(&file).unwrap();
        }
        assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_short_passphrase_is_refused_before_anything_is_written() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join(".ssh");
        // Eleven characters, more bytes.
        let short = Passphrase::new("é".repeat(11)).unwrap();
        assert_eq!(code(create_in(&folder, Some(short))), "invalid_request");
        assert!(!folder.exists());
    }

    #[test]
    fn what_is_missing_is_told_apart() {
        let home = tempfile::tempdir().unwrap();
        let files = ["id_ed25519", "id_rsa"].map(|name| home.path().join(name));
        let found = || lacking(&files).map(|f| f.code).unwrap_or_default();
        assert_eq!(found(), "git_key_missing");
        fs::write(&files[1], "x").unwrap();
        assert_eq!(found(), "git_key_no_public");
        assert_eq!(
            lacking(&files).unwrap().subject,
            Some(files[1].display().to_string())
        );
        // One key to show is enough.
        fs::write(public_of(&files[0]), "x").unwrap();
        assert_eq!(found(), "");
    }

    #[cfg(unix)]
    #[test]
    fn the_keys_of_the_configuration_of_ssh_are_looked_at() {
        let said = "user git\nidentityfile ~/.ssh/github\nidentityfile /keys/one\n\
                    identityfile relative\nidentitiesonly no\n";
        assert_eq!(
            files_in(said, Path::new("/home/me/.ssh")),
            [Path::new("/home/me/.ssh/github"), Path::new("/keys/one")]
        );
    }
}
