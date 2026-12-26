//! Where the client finds the programs of Spillway it runs on the workstation. The desktop
//! application is not started from a terminal, so its `PATH` may not be the operator's: it looks
//! beside its own executable first, then where Spillway installs programs, then in the `PATH`.
//! The command line keeps to the `PATH`.
//!
//! What is found gets run with the operator's rights: a file that another account could have
//! written is never run, and a relative folder of the `PATH` is never searched.

use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

use spillway_routing::plain;

use crate::failure::{failed, Failure};

pub const PROJECT: &str = "spillway-project";

/// The folder of the desktop application, once it said that it is one.
static APPLICATION: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Called once by the desktop application, before anything is run.
pub fn this_is_the_application() {
    let folder = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.to_path_buf()));
    let _ = APPLICATION.set(folder);
}

/// Whether the desktop application runs, and not the command line, which has a terminal.
pub fn is_the_application() -> bool {
    APPLICATION.get().is_some()
}

/// Why a program cannot be run.
#[derive(Debug, PartialEq, Eq)]
pub enum Trouble {
    Missing,
    /// Another account can write it, or its folder.
    Unsafe(PathBuf),
    /// It is there, at another version (`None`: it does not say which).
    Version(Option<String>),
}

impl Trouble {
    /// The refusal, which names the program.
    pub fn of(&self, name: &str) -> Failure {
        let (code, message) = match self {
            Self::Missing => ("program_missing", missing(name)),
            Self::Unsafe(path) => (
                "program_unsafe",
                format!(
                    "{} can be written by other accounts: it is not run",
                    plain(&path.display().to_string())
                ),
            ),
            Self::Version(found) => (
                "program_version",
                format!(
                    "{name} is at version {}, this client needs {}",
                    found.as_deref().unwrap_or("unknown"),
                    spillway_common::version()
                ),
            ),
        };
        Failure {
            code: code.into(),
            subject: Some(name.into()),
            ..failed(message)
        }
    }
}

fn missing(name: &str) -> String {
    format!("{name} is not on this workstation")
}

/// Whether a local call failed because its program is not there.
pub fn is_missing(why: &str, name: &str) -> bool {
    why.contains(&missing(name))
}

/// Where the application puts the programs it installs: a folder of its own, so that it never
/// replaces what `spillway-env install` or the operator put elsewhere.
pub fn own_folder() -> Option<PathBuf> {
    own_folder_in(cfg!(windows), |name| std::env::var_os(name))
}

fn own_folder_in(windows: bool, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let absolute = |name: &str| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
    if windows {
        absolute("LOCALAPPDATA").map(|p| p.join("spillway").join("bin"))
    } else {
        absolute("XDG_DATA_HOME")
            .or_else(|| absolute("HOME").map(|p| p.join(".local/share")))
            .map(|p| p.join("spillway/bin"))
    }
}

pub fn file_name(program: &str) -> String {
    format!("{program}{}", std::env::consts::EXE_SUFFIX)
}

fn folders() -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::split_paths(&path).filter(|p| p.is_absolute());
    match APPLICATION.get() {
        Some(beside) => {
            let home = std::env::var_os("HOME").map(PathBuf::from);
            let user = home.filter(|h| h.is_absolute() && !cfg!(windows));
            beside
                .clone()
                .into_iter()
                .chain(own_folder())
                .chain(user.map(|h| h.join(".local/bin")))
                .chain(path)
                .collect()
        }
        None => path.collect(),
    }
}

/// Who owns a file or a folder, and who may write it.
#[cfg(unix)]
#[derive(Clone, Copy)]
struct Held {
    uid: u32,
    gid: u32,
    mode: u32,
}

#[cfg(unix)]
impl Held {
    fn of(path: &Path) -> Option<Self> {
        use std::os::unix::fs::MetadataExt;
        path.metadata().ok().map(|m| Self {
            uid: m.uid(),
            gid: m.gid(),
            mode: m.mode(),
        })
    }

    /// An owner can always give itself the right to write.
    fn owned(self, me: u32) -> bool {
        self.uid == me || self.uid == 0
    }

    /// Most systems give each account a group of its own, of the same number. Root decides who
    /// shares the group of what it owns.
    fn shared(self, me: u32) -> bool {
        self.mode & 0o002 != 0 || (self.mode & 0o020 != 0 && self.uid != 0 && self.gid != me)
    }

    /// Only `me` and root can write it.
    fn closed(self, me: u32) -> bool {
        self.owned(me) && !self.shared(me)
    }

    /// Only `me` and root can replace what `me` has in this folder: others may add files where
    /// the sticky bit keeps ours in place.
    fn keeps(self, me: u32) -> bool {
        const STICKY: u32 = 0o1000;
        self.owned(me) && (!self.shared(me) || self.mode & STICKY != 0)
    }
}

/// Whether only this account and root can change the program at `path`.
#[cfg(unix)]
fn is_ours(path: &Path) -> bool {
    let me = rustix::process::geteuid().as_raw();
    let closed = |p: &Path| Held::of(p).is_some_and(|h| h.closed(me));
    let kept = |folder: &Path| {
        closed(folder)
            && folder
                .ancestors()
                .skip(1)
                .all(|p| Held::of(p).is_some_and(|h| h.keeps(me)))
    };
    // A link and the file it leads to: either could be replaced.
    let (Some(folder), Ok(real)) = (path.parent(), path.canonicalize()) else {
        return false;
    };
    folder.canonicalize().is_ok_and(|f| kept(&f))
        && real.parent().is_some_and(kept)
        && closed(&real)
}

/// Windows keeps the folders of an account to that account; their access lists are not read.
#[cfg(not(unix))]
fn is_ours(_: &Path) -> bool {
    true
}

#[cfg(unix)]
fn can_run(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn can_run(path: &Path) -> bool {
    path.is_file()
}

/// The first program of that name that `accept` takes. The trouble is the one of the first file
/// that was there.
fn first(
    folders: &[PathBuf],
    program: &str,
    accept: impl Fn(&Path) -> Result<(), Trouble>,
) -> Result<PathBuf, Trouble> {
    let mut trouble = None;
    for folder in folders {
        let path = folder.join(file_name(program));
        if !can_run(&path) {
            continue;
        }
        let found = if is_ours(&path) {
            accept(&path)
        } else {
            Err(Trouble::Unsafe(path.clone()))
        };
        match found {
            Ok(()) => return Ok(path),
            Err(why) => trouble = trouble.or(Some(why)),
        }
    }
    Err(trouble.unwrap_or(Trouble::Missing))
}

/// The absolute path of a program of Spillway.
pub fn find(program: &str) -> Result<PathBuf, Trouble> {
    first(&folders(), program, |_| Ok(()))
}

/// The same, at the version of this client: they are released together.
pub fn find_same_version(program: &str) -> Result<PathBuf, Trouble> {
    first(&folders(), program, |path| {
        let found = version_of(path, program);
        if found.as_deref() == Some(spillway_common::version()) {
            Ok(())
        } else {
            Err(Trouble::Version(found))
        }
    })
}

/// What `<program> --version` answers: its name, then its version.
pub fn version_of(path: &Path, program: &str) -> Option<String> {
    let mut command = Command::new(path);
    quiet(&mut command);
    command.arg("--version").stdin(Stdio::null());
    let mut output = command.output();
    // A file just written stays busy while another thread starts a program: a moment at most.
    for _ in 0..50 {
        match &output {
            Err(e) if e.kind() == ErrorKind::ExecutableFileBusy => {
                thread::sleep(Duration::from_millis(10));
                output = command.output();
            }
            _ => break,
        }
    }
    let output = output.ok().filter(|o| o.status.success())?;
    let text = String::from_utf8(output.stdout).ok()?;
    let version = text.trim().strip_prefix(program)?.strip_prefix(' ')?;
    let short: String = version.chars().take(40).collect();
    Some(plain(&short))
}

/// From the desktop application, a program must not open a console window.
pub fn quiet(command: &mut Command) {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(command, 0x0800_0000);
    #[cfg(not(windows))]
    let _ = command;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_of_the_application_follows_the_system() {
        let base = std::env::temp_dir();
        let only = |wanted: &'static str| {
            let base = base.clone();
            move |name: &str| (name == wanted).then(|| base.clone().into_os_string())
        };
        let bin = base.join("spillway").join("bin");
        assert_eq!(own_folder_in(true, only("LOCALAPPDATA")), Some(bin.clone()));
        assert_eq!(own_folder_in(true, only("HOME")), None);
        assert_eq!(own_folder_in(false, only("XDG_DATA_HOME")), Some(bin));
        assert_eq!(
            own_folder_in(false, only("HOME")),
            Some(base.join(".local/share/spillway/bin"))
        );
        assert_eq!(own_folder_in(false, |_| Some("relative".into())), None);
    }

    #[cfg(unix)]
    mod unix {
        use super::super::*;
        use std::fs;
        use std::os::unix::fs::PermissionsExt;

        fn mode(path: &Path, mode: u32) {
            fs::set_permissions(path, PermissionsExt::from_mode(mode)).unwrap();
        }

        /// Folders `a` and `b`, each with a program `tool` of this account.
        fn two() -> (tempfile::TempDir, [PathBuf; 2]) {
            let dir = tempfile::tempdir().unwrap();
            let folders = ["a", "b"].map(|n| dir.path().join(n));
            for folder in &folders {
                fs::create_dir(folder).unwrap();
                mode(folder, 0o755);
                fs::write(folder.join("tool"), "").unwrap();
                mode(&folder.join("tool"), 0o755);
            }
            (dir, folders)
        }

        fn tool(folders: &[PathBuf]) -> Result<PathBuf, Trouble> {
            first(folders, "tool", |_| Ok(()))
        }

        #[test]
        fn the_first_folder_wins_and_nothing_found_is_missing() {
            let (_dir, folders) = two();
            assert_eq!(tool(&folders), Ok(folders[0].join("tool")));
            assert_eq!(first(&folders, "other", |_| Ok(())), Err(Trouble::Missing));
            // Not a program.
            mode(&folders[0].join("tool"), 0o644);
            assert_eq!(tool(&folders), Ok(folders[1].join("tool")));
        }

        #[test]
        fn what_another_account_can_write_is_never_run() {
            let (dir, folders) = two();
            let [a, b] = folders.clone().map(|f| f.join("tool"));
            for (path, open) in [(folders[0].clone(), 0o777), (a.clone(), 0o757)] {
                mode(&path, open);
                assert_eq!(tool(&folders), Ok(b.clone()), "{path:?}");
                assert_eq!(tool(&folders[..1]), Err(Trouble::Unsafe(a.clone())));
                mode(&path, 0o755);
            }
            // Someone could replace the whole folder.
            mode(dir.path(), 0o777);
            assert_eq!(tool(&folders), Err(Trouble::Unsafe(a.clone())));
            // The sticky bit prevents it.
            mode(dir.path(), 0o1777);
            assert_eq!(tool(&folders), Ok(a));
        }

        #[test]
        fn a_folder_of_another_account_keeps_nothing_in_place() {
            const ME: u32 = 1000;
            const OTHER: u32 = 1001;
            let held = |uid, gid, mode| Held { uid, gid, mode };
            for (folder, keeps) in [
                (held(ME, ME, 0o755), true),
                (held(ME, ME, 0o775), true),
                (held(0, 0, 0o755), true),
                (held(0, 0, 0o1777), true),
                (held(0, 0, 0o777), false),
                (held(ME, OTHER, 0o775), false),
                // Its owner can rename what is in it, whatever the mode says.
                (held(OTHER, OTHER, 0o755), false),
                (held(OTHER, OTHER, 0o1777), false),
            ] {
                assert_eq!(
                    folder.keeps(ME),
                    keeps,
                    "{} {} {:o}",
                    folder.uid,
                    folder.gid,
                    folder.mode
                );
            }
            // The program itself: the sticky bit protects nothing there.
            assert!(held(ME, ME, 0o755).closed(ME));
            assert!(!held(ME, ME, 0o1777).closed(ME));
            assert!(!held(OTHER, OTHER, 0o755).closed(ME));
        }

        #[test]
        fn a_link_is_judged_with_the_file_it_leads_to() {
            let (_dir, folders) = two();
            let link = folders[0].join("tool");
            fs::remove_file(&link).unwrap();
            std::os::unix::fs::symlink(folders[1].join("tool"), &link).unwrap();
            assert_eq!(tool(&folders[..1]), Ok(link.clone()));
            mode(&folders[1], 0o777);
            assert_eq!(tool(&folders[..1]), Err(Trouble::Unsafe(link)));
        }

        #[test]
        fn a_refused_version_leaves_its_place_to_the_next() {
            let (_dir, folders) = two();
            let old = |path: &Path| {
                if path.starts_with(&folders[0]) {
                    Err(Trouble::Version(Some("0.0.1".into())))
                } else {
                    Ok(())
                }
            };
            assert_eq!(first(&folders, "tool", old), Ok(folders[1].join("tool")));
            assert_eq!(
                first(&folders[..1], "tool", old),
                Err(Trouble::Version(Some("0.0.1".into())))
            );
        }
    }
}
