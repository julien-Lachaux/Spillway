//! Git calls, read-only except `set_hooks_path`. Git runs without its inherited repository
//! variables (a hook sets them), never writes an index and never fetches a missing object.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use crate::output::Problem;

fn git(dir: &Path, args: &[&str]) -> Result<Output, Problem> {
    command(dir, args)
        .stdin(Stdio::null())
        .output()
        .map_err(cannot_run)
}

fn cannot_run(e: std::io::Error) -> Problem {
    Problem::io("", format!("cannot run git: {e}."))
}

fn command(dir: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(dir);
    cmd.args(["--literal-pathspecs", "-c", "core.fsmonitor=false"]);
    cmd.args(args);
    for var in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_PREFIX",
        "GIT_COMMON_DIR",
        "GIT_NAMESPACE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    ] {
        cmd.env_remove(var);
    }
    cmd.env("LC_ALL", "C")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        // What is checked must be what is pushed, not a local replacement of it.
        .env("GIT_NO_REPLACE_OBJECTS", "1");
    cmd
}

fn failed(what: &str, o: &Output) -> Problem {
    let why = String::from_utf8_lossy(&o.stderr);
    Problem::io("", format!("{what}: {}", why.trim()))
}

/// The top level of the work tree containing `dir`.
pub fn project_root(dir: &Path) -> Result<PathBuf, Problem> {
    if !dir.is_dir() {
        return Err(Problem::usage(format!(
            "The project folder '{}' does not exist.",
            dir.display()
        )));
    }
    let o = git(dir, &["rev-parse", "--show-toplevel"])?;
    if !o.status.success() {
        let why = String::from_utf8_lossy(&o.stderr);
        if why.contains("not a git repository") || why.contains("must be run in a work tree") {
            return Err(Problem::usage(format!(
                "'{}' is not inside a Git work tree. Run the command from the project, or give \
                 --project-dir <path>.",
                dir.display()
            )));
        }
        return Err(failed("cannot find the project root", &o));
    }
    let top = o.stdout.strip_suffix(b"\n").unwrap_or(&o.stdout);
    path_from_git(top)
}

#[cfg(unix)]
fn path_from_git(bytes: &[u8]) -> Result<PathBuf, Problem> {
    use std::os::unix::ffi::OsStrExt;
    Ok(PathBuf::from(std::ffi::OsStr::from_bytes(bytes)))
}

#[cfg(not(unix))]
fn path_from_git(bytes: &[u8]) -> Result<PathBuf, Problem> {
    std::str::from_utf8(bytes)
        .map(PathBuf::from)
        .map_err(|_| Problem::io("", "the path of the project is not valid text."))
}

/// The full id of the commit named `rev`.
pub fn commit_id(root: &Path, rev: &str) -> Result<String, Problem> {
    let name = format!("{rev}^{{commit}}");
    let o = git(
        root,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &name,
        ],
    )?;
    if o.status.success() {
        return Ok(String::from_utf8_lossy(&o.stdout).trim().to_string());
    }
    let full_id = matches!(rev.len(), 40 | 64) && rev.bytes().all(|b| b.is_ascii_hexdigit());
    if full_id {
        // The caller named an exact commit: this copy of the repository lacks it.
        return Err(Problem::io(
            "",
            format!("commit {rev} is not in this copy of the repository."),
        )
        .fix("Make sure the commit is sent to the machine that runs the check."));
    }
    Err(Problem::usage(format!("'{rev}' does not name a commit.")))
}

/// Mode and object id of `path` in the tree of `commit`.
pub fn tree_entry(
    root: &Path,
    commit: &str,
    path: &str,
) -> Result<Option<(String, String)>, Problem> {
    let o = git(root, &["ls-tree", "-z", "--full-tree", commit, "--", path])?;
    if !o.status.success() {
        return Err(failed("cannot read the commit", &o));
    }
    // `<mode> <type> <object>\t<path>\0`, or nothing.
    let line = String::from_utf8_lossy(&o.stdout);
    let mut fields = line.split('\t').next().unwrap_or("").split(' ');
    Ok(match (fields.next(), fields.next(), fields.next()) {
        (Some(mode), Some(_), Some(id)) => Some((mode.to_string(), id.to_string())),
        _ => None,
    })
}

/// Object id of the regular file at `path` in the tree of `commit`, following symbolic links
/// inside that tree only. `path` must not contain a line break.
pub fn linked_file(root: &Path, commit: &str, path: &str) -> Result<Option<String>, Problem> {
    let mut child = command(root, &["cat-file", "--batch-check", "--follow-symlinks"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(cannot_run)?;
    // One line, and Git answers after reading it: neither side can block the other. A failed
    // write means that Git stopped, which its status tells better.
    if let Some(mut stdin) = child.stdin.take() {
        let _ = writeln!(stdin, "{commit}:{path}");
    }
    let o = child.wait_with_output().map_err(cannot_run)?;
    if !o.status.success() {
        return Err(failed("cannot read the commit", &o));
    }
    // `<object> blob <size>`, or why there is no such file (missing, dangling, out of the tree).
    let answer = String::from_utf8_lossy(&o.stdout);
    // A path with spaces could make the second kind of answer look like the first one.
    let is_id = |s: &str| matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit());
    let mut fields = answer.lines().next().unwrap_or("").split(' ');
    Ok(match (fields.next(), fields.next(), fields.next()) {
        (Some(id), Some("blob"), Some(_)) if is_id(id) => Some(id.to_string()),
        _ => None,
    })
}

pub fn blob_size(root: &Path, id: &str) -> Result<u64, Problem> {
    let o = git(root, &["cat-file", "-s", id])?;
    String::from_utf8_lossy(&o.stdout)
        .trim()
        .parse()
        .map_err(|_| failed("cannot read an object of the commit", &o))
}

pub fn blob(root: &Path, id: &str) -> Result<Vec<u8>, Problem> {
    let o = git(root, &["cat-file", "blob", id])?;
    if !o.status.success() {
        return Err(failed("cannot read an object of the commit", &o));
    }
    Ok(o.stdout)
}

/// At most `limit` bytes from the start of an object, however large it is.
pub fn blob_start(root: &Path, id: &str, limit: usize) -> Result<Vec<u8>, Problem> {
    let mut child = command(root, &["cat-file", "blob", id])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(cannot_run)?;
    let mut bytes = Vec::new();
    let read = match child.stdout.take() {
        Some(stdout) => stdout.take(limit as u64).read_to_end(&mut bytes),
        None => Ok(0),
    };
    // The pipe is closed: Git stops there if it had more to write.
    let status = child.wait().map_err(cannot_run)?;
    read.map_err(cannot_run)?;
    if !status.success() && bytes.len() < limit {
        return Err(Problem::io("", "cannot read an object of the commit."));
    }
    Ok(bytes)
}

/// The paths among `paths` that differ from the last commit: modified, untracked or ignored.
pub fn uncommitted(root: &Path, paths: &[&str]) -> Result<Vec<String>, Problem> {
    let mut args = vec![
        "status",
        "--porcelain",
        "-z",
        "--no-renames",
        "--untracked-files=all",
        "--ignored=matching",
        "--",
    ];
    args.extend_from_slice(paths);
    let o = git(root, &args)?;
    if !o.status.success() {
        return Err(failed("cannot read the state of the project", &o));
    }
    // `XY <path>` for each entry.
    Ok(o.stdout
        .split(|&b| b == 0)
        .filter_map(|e| e.get(3..))
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .collect())
}

/// `(path, url)` of each submodule that `.gitmodules` declares.
pub fn submodules(root: &Path) -> Result<Vec<(String, String)>, Problem> {
    if !root.join(".gitmodules").is_file() {
        return Ok(Vec::new());
    }
    let o = git(
        root,
        &[
            "config",
            "-z",
            "-f",
            ".gitmodules",
            "--get-regexp",
            "^submodule\\.",
        ],
    )?;
    // 1: no such entry.
    if !o.status.success() && o.status.code() != Some(1) {
        return Err(failed("cannot read .gitmodules", &o));
    }
    let text = String::from_utf8_lossy(&o.stdout);
    let entries: Vec<_> = text
        .split('\0')
        .filter_map(|e| e.split_once('\n'))
        .collect();
    let value = |key: &str| entries.iter().find(|e| e.0 == key).map(|e| e.1);
    Ok(entries
        .iter()
        .filter_map(|(key, url)| {
            let name = key.strip_suffix(".url")?;
            let path = value(&format!("{name}.path")).unwrap_or(name);
            Some((path.to_string(), url.to_string()))
        })
        .collect())
}

/// `core.hooksPath` as Git would apply it, from any configuration file, with `~` expanded. A
/// relative value is relative to the top of the work tree.
pub fn hooks_path(root: &Path) -> Result<Option<PathBuf>, Problem> {
    let o = git(root, &["config", "--type=path", "--get", "core.hooksPath"])?;
    match o.status.code() {
        Some(0) => path_from_git(o.stdout.strip_suffix(b"\n").unwrap_or(&o.stdout)).map(Some),
        Some(1) => Ok(None),
        _ => Err(failed("cannot read the Git configuration", &o)),
    }
}

/// The Git directory that every work tree of this clone shares.
pub fn common_dir(root: &Path) -> Result<PathBuf, Problem> {
    let o = git(root, &["rev-parse", "--git-common-dir"])?;
    if !o.status.success() {
        return Err(failed("cannot find the Git directory", &o));
    }
    let dir = o.stdout.strip_suffix(b"\n").unwrap_or(&o.stdout);
    Ok(root.join(path_from_git(dir)?))
}

/// Whether the clone's own hooks folder holds hooks that `core.hooksPath` would switch off.
pub fn has_local_hooks(root: &Path) -> Result<bool, Problem> {
    let o = git(root, &["rev-parse", "--git-path", "hooks"])?;
    if !o.status.success() {
        return Err(failed("cannot find the hooks folder", &o));
    }
    let dir = o.stdout.strip_suffix(b"\n").unwrap_or(&o.stdout);
    let Ok(entries) = std::fs::read_dir(root.join(path_from_git(dir)?)) else {
        return Ok(false);
    };
    Ok(entries
        .flatten()
        .any(|e| !e.file_name().to_string_lossy().ends_with(".sample")))
}

/// Set `core.hooksPath` in the configuration of this clone only.
pub fn set_hooks_path(root: &Path, value: &Path) -> Result<(), Problem> {
    let o = command(root, &["config", "--local", "core.hooksPath"])
        .arg(value)
        .stdin(Stdio::null())
        .output()
        .map_err(cannot_run)?;
    if !o.status.success() {
        return Err(failed("cannot set core.hooksPath", &o));
    }
    Ok(())
}
