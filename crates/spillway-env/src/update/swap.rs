//! Replacing the installed binaries: each in one rename, all of them or none.

use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use semver::Version;
use serde_json::Value;
use spillway_common::release::LICENCES;

use crate::install::write_licences;
use crate::machine::Machine;
use crate::process;

/// Where the binaries of a remote environment are, owned by root.
pub const BIN_DIR: &str = "usr/local/bin";
/// What the service updates, when installed.
pub const BINARIES: [&str; 4] = [
    "spillway-env",
    "spillway-log",
    "spillway-orchestrator",
    "spillway-project",
];
const VERSION_LIMIT: Duration = Duration::from_secs(20);
/// A program being started closes what it inherited at once.
const CLOSE_LIMIT: Duration = Duration::from_secs(3);

pub fn installed(machine: &Machine) -> Vec<&'static str> {
    let folder = machine.path(BIN_DIR);
    BINARIES
        .into_iter()
        .filter(|name| folder.join(name).is_file())
        .collect()
}

/// Whether the program at `file` says it is `name` at `version`. `spillway-env` answers with the
/// line of the contract, which the client reads.
async fn answers(
    machine: &Machine,
    file: &Path,
    name: &str,
    version: &Version,
) -> Result<(), String> {
    let contract = name == "spillway-env";
    let args: &[&str] = if contract {
        &["version"]
    } else {
        &["--version"]
    };
    let done = process::run(machine, file, args, VERSION_LIMIT).await?;
    let said = done.stdout.trim();
    let right = if contract {
        serde_json::from_str::<Value>(said)
            .is_ok_and(|v| v["name"] == name && v["version"] == version.to_string())
    } else {
        said == format!("{name} {version}")
    };
    if done.code == Some(0) && right {
        Ok(())
    } else {
        Err(format!("the new {name} does not answer as {version}"))
    }
}

async fn executable(from: &Path, to: &Path) -> io::Result<()> {
    let _ = fs::remove_file(to);
    let mut options = File::options();
    options.write(true).create_new(true);
    // Until it is ready, no other account can open it, so none can take its lock.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(to)?;
    let locked = file.lock().is_ok();
    io::copy(&mut File::open(from)?, &mut file)?;
    drop(file);
    if locked {
        wait_until_closed(to, CLOSE_LIMIT).await?;
    }
    #[cfg(unix)]
    fs::set_permissions(to, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    Ok(())
}

/// Wait until nothing holds the descriptor through which `file` was written and locked. A program
/// that another thread starts at that time inherits a copy until its `exec`, and Linux refuses to
/// run a file open for writing ("Text file busy"). The lock lasts as long as the last copy.
///
/// Never longer than `limit`: whoever can open the file can hold a lock on it. The file is then
/// run anyway, and says itself if it cannot.
async fn wait_until_closed(file: &Path, limit: Duration) -> io::Result<()> {
    let file = File::open(file)?;
    let deadline = Instant::now() + limit;
    while matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock))
        && Instant::now() < deadline
    {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    Ok(())
}

/// Install in `folder` the `names` downloaded in `work`. The previous files are kept as `<name>.previous`;
/// they come back if a new one does not answer as `version`.
pub async fn install(
    machine: &Machine,
    folder: &Path,
    version: &Version,
    names: &[&str],
    work: &Path,
) -> Result<(), String> {
    let new = |name: &str| folder.join(format!(".{name}.new"));
    // Everything is next to its destination and has answered before anything is replaced.
    for name in names {
        executable(&work.join(name), &new(name))
            .await
            .map_err(|e| format!("cannot write {name}: {e}"))?;
        if let Err(why) = answers(machine, &new(name), name, version).await {
            for name in names {
                let _ = fs::remove_file(new(name));
            }
            return Err(why);
        }
    }
    let mut replaced: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    let mut result = Ok(());
    for name in names {
        let file = folder.join(name);
        let previous = folder.join(format!("{name}.previous"));
        let _ = fs::remove_file(&previous);
        let kept = match file.exists() {
            true => fs::hard_link(&file, &previous).map(|()| Some(previous)),
            false => Ok(None),
        };
        result = match kept.and_then(|kept| fs::rename(new(name), &file).map(|()| kept)) {
            Ok(kept) => {
                replaced.push((file.clone(), kept));
                answers(machine, &file, name, version).await
            }
            Err(e) => Err(format!("cannot replace {name}: {e}")),
        };
        if result.is_err() {
            break;
        }
    }
    if let Err(why) = &result {
        for (file, previous) in replaced {
            let restored = match previous {
                Some(previous) => fs::rename(previous, &file),
                None => fs::remove_file(&file),
            };
            if let Err(e) = restored {
                return Err(format!(
                    "{why}; and {} is not restored: {e}",
                    file.display()
                ));
            }
        }
    }
    for name in names {
        let _ = fs::remove_file(new(name));
    }
    // The binaries are in place and answer: a text that cannot be written does not undo them.
    if let (Ok(()), Ok(text)) = (&result, fs::read(work.join(LICENCES))) {
        if let Err(e) = write_licences(folder, &text) {
            crate::log(&e.message);
        }
    }
    result
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn script(file: &Path, body: &str) {
        fs::write(file, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }

    #[tokio::test]
    async fn a_new_file_is_ready_once_every_copy_of_its_descriptor_is_closed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("program");
        let file = File::create_new(&path).unwrap();
        file.lock().unwrap();
        // What a program being started holds.
        let copy = file.try_clone().unwrap();
        drop(file);
        let (closing, closed) = std::sync::mpsc::channel();
        let holder = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            closing.send(()).unwrap();
            drop(copy);
        });
        wait_until_closed(&path, Duration::from_secs(20))
            .await
            .unwrap();
        closed.try_recv().expect("it did not wait");
        holder.join().unwrap();
    }

    #[tokio::test]
    async fn a_lock_that_is_never_released_does_not_stop_the_installation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("program");
        fs::write(&path, "").unwrap();
        // Reading is enough to take it.
        let other = File::open(&path).unwrap();
        other.lock().unwrap();
        let limit = Duration::from_millis(100);
        let waited = tokio::time::timeout(CLOSE_LIMIT, wait_until_closed(&path, limit)).await;
        waited.expect("it waits without limit").unwrap();
        drop(other);
    }

    #[tokio::test]
    async fn a_new_file_can_be_run_once_ready() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("from"), dir.path().join("to"));
        script(&from, "exit 0");
        executable(&from, &to).await.unwrap();
        assert_eq!(
            fs::metadata(&to).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }

    #[tokio::test]
    async fn a_binary_that_fails_after_the_switch_brings_everything_back() {
        let dir = tempfile::tempdir().unwrap();
        let machine = Machine {
            root: dir.path().into(),
            home: Some(dir.path().into()),
            programs: None,
            uid: Some(0),
            session: None,
        };
        let bin = machine.path(BIN_DIR);
        let work = dir.path().join("work");
        for folder in [&bin, &work] {
            fs::create_dir_all(folder).unwrap();
        }
        for name in ["spillway-log", "spillway-project"] {
            script(&bin.join(name), "echo old");
        }
        assert_eq!(installed(&machine), ["spillway-log", "spillway-project"]);
        let names = ["spillway-log", "spillway-project"];
        let v = Version::new(2, 0, 0);
        script(&work.join("spillway-log"), "echo spillway-log 2.0.0");
        // Right beside its destination, wrong once in place.
        script(
            &work.join("spillway-project"),
            "case $0 in *.new) echo spillway-project 2.0.0 ;; *) exit 1 ;; esac",
        );
        assert!(install(&machine, &bin, &v, &names, &work).await.is_err());
        for name in names {
            let text = fs::read_to_string(bin.join(name)).unwrap();
            assert!(text.contains("echo old"), "{name}: {text}");
        }

        script(
            &work.join("spillway-project"),
            "echo spillway-project 2.0.0",
        );
        install(&machine, &bin, &v, &names, &work).await.unwrap();
        let text = fs::read_to_string(bin.join("spillway-log")).unwrap();
        assert!(text.contains("2.0.0"));
        assert!(bin.join("spillway-log.previous").is_file());
        assert!(!bin.join(".spillway-log.new").exists());
    }
}
