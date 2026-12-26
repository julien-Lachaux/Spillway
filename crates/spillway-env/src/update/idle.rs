//! Whether binaries may be switched: no agent runs and no workspace is being changed. What
//! cannot be known counts as busy.

use std::fs::{self, File};
use std::io;
use std::path::Path;

use crate::machine::{open_untrusted, read_bounded, Machine};

/// Command names of the agent programs.
const AGENT_PROGRAMS: [&str; 6] = ["claude", "codex", "gemini", "vibe", "aider", "opencode"];
const MAX_ENVIRON: u64 = 1 << 20;

/// The workspace locks of the agent account, held while this lives: no `up` starts meanwhile.
pub struct Locks(#[allow(dead_code)] Vec<File>);

/// Take every lock that is there. Nothing is created: a file of root would shut the agents out.
pub fn lock(state: &Path) -> Result<Locks, String> {
    let busy = || "a workspace command is in progress".to_string();
    let mut held = Vec::new();
    let entries = match fs::read_dir(state.join("locks")) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Locks(held)),
        Err(e) => return Err(format!("the locks cannot be read: {e}")),
    };
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        let file = open_untrusted(&path).map_err(|e| format!("a lock cannot be opened: {e}"))?;
        file.try_lock().map_err(|_| busy())?;
        held.push(file);
    }
    Ok(Locks(held))
}

/// An agent is a process of the agent account that is a known agent program, or that carries the
/// identity of a model (`SPILLWAY_MODEL`).
pub fn no_agent(machine: &Machine, uid: u32) -> Result<(), String> {
    let proc = machine.path("proc");
    let unknown = |e: io::Error| format!("the processes cannot be read: {e}");
    for entry in fs::read_dir(&proc).map_err(unknown)? {
        let entry = entry.map_err(unknown)?;
        let name = entry.file_name();
        let Some(pid) = name
            .to_str()
            .filter(|n| n.bytes().all(|b| b.is_ascii_digit()))
        else {
            continue;
        };
        if owner(&entry.path()) != Some(uid) {
            continue;
        }
        let read = |file: &str| match read_bounded(&entry.path().join(file), MAX_ENVIRON) {
            Ok(bytes) => Ok(Some(bytes)),
            // It ended meanwhile.
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(unknown(e)),
        };
        let program = read("comm")?.unwrap_or_default();
        let program = String::from_utf8_lossy(&program);
        let model = read("environ")?.is_some_and(|environ| {
            environ.split(|b| *b == 0).any(|v| {
                v.strip_prefix(b"SPILLWAY_MODEL=")
                    .is_some_and(|m| !m.is_empty() && m != b"human")
            })
        });
        if model || AGENT_PROGRAMS.contains(&program.trim()) {
            return Err(format!("an agent is running (process {pid})"));
        }
    }
    Ok(())
}

#[cfg(unix)]
fn owner(path: &Path) -> Option<u32> {
    fs::metadata(path)
        .ok()
        .map(|m| std::os::unix::fs::MetadataExt::uid(&m))
}

#[cfg(not(unix))]
fn owner(_path: &Path) -> Option<u32> {
    None
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_held_lock_or_an_agent_process_is_busy() {
        let dir = tempfile::tempdir().unwrap();
        let machine = Machine {
            root: dir.path().join("root"),
            home: None,
            programs: None,
            uid: Some(0),
            session: None,
        };
        let uid = owner(dir.path()).unwrap();
        let process = |pid: &str, comm: &str, environ: &str| {
            let folder = machine.path("proc").join(pid);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("comm"), comm).unwrap();
            fs::write(folder.join("environ"), environ).unwrap();
        };
        process("1", "bash\n", "HOME=/x\0SPILLWAY_MODEL=human\0");
        assert_eq!(no_agent(&machine, uid), Ok(()));
        process("2", "node\n", "SPILLWAY_MODEL=a/b@1\0");
        assert!(no_agent(&machine, uid).is_err());
        // Another account's processes are not agents of this one.
        assert_eq!(no_agent(&machine, uid + 1), Ok(()));
        fs::remove_dir_all(machine.path("proc/2")).unwrap();
        process("3", "claude\n", "");
        assert!(no_agent(&machine, uid).is_err());

        let state = dir.path().join("state");
        assert!(lock(&state).is_ok());
        assert!(!state.exists());
        fs::create_dir_all(state.join("locks")).unwrap();
        fs::write(state.join("locks/demo.lock"), "").unwrap();
        let held = File::open(state.join("locks/demo.lock")).unwrap();
        held.try_lock().unwrap();
        assert!(lock(&state).is_err());
        drop(held);
        // A process another test is starting holds a copy of the descriptor until it runs.
        let taken = (0..100).find_map(|_| {
            let taken = lock(&state).ok();
            if taken.is_none() {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            taken
        });
        assert_eq!(taken.expect("the lock is free again").0.len(), 1);
    }
}
