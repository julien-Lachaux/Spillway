//! The environment file a project declares (`workspace.env_file`): Spillway writes its own block of
//! it in the worktree, with the names and the ports of the workspace, before anything starts.
//!
//! The worktree is untrusted: the file is reached folder by folder without following a link, and
//! replaced, never written through. The variables only go to the file, never to the environment of
//! the project's commands: their approval does not cover them.

use std::collections::{BTreeMap, BTreeSet};
use std::net::{Ipv4Addr, Ipv6Addr, TcpListener};
use std::ops::RangeInclusive;

use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_project::definition::EnvFile;

use super::git::Git;
use super::project::Definition;
use super::store::Record;
use super::{route, runtime, Context};

/// Below the ports Linux gives to outgoing connections, which come and go.
const PORTS: RangeInclusive<u16> = 20000..=29999;
const MAX_PORTS: usize = 20;
const MAX_BYTES: u64 = 256 * 1024;
const BEGIN: &str = "# >>> spillway: written at each start of the workspace, do not edit";
const END: &str = "# <<< spillway";

fn refused(path: &str, why: &str) -> ContractError {
    ContractError::new(
        ErrorCode::NotConfigured,
        format!("workspace.env_file: {path}: {why}"),
    )
    .detail("path", path)
}

/// Reserve the ports and write the file. Nothing declared: no port is kept. `record.url` is that
/// of this start.
pub async fn prepare(
    context: &Context<'_>,
    record: &mut Record,
    definition: &Definition,
) -> Result<(), ContractError> {
    let Some(file) = &definition.env_file else {
        if !record.ports.is_empty() {
            record.ports.clear();
            context.store.save(record)?;
        }
        return Ok(());
    };
    let path = file.path.as_str();
    for argv in [&definition.up, &definition.down] {
        if file.is_covered(argv.as_deref().unwrap_or_default(), &definition.reads) {
            return Err(refused(
                path,
                "the approval of workspace.up or workspace.down would cover it, and it differs in \
                 each workspace: take it out of their arguments and of workspace.reads",
            ));
        }
    }
    let spillways = |part: &str| matches!(part, ".git" | ".spillway");
    if path.split('/').any(spillways) {
        return Err(refused(path, "this place is not the project's"));
    }
    // Neither committed nor in the way of `down`, which refuses untracked files.
    if !Git::new(context.machine)?
        .is_ignored(&record.worktree, path)
        .await?
    {
        return Err(refused(
            path,
            "Git must ignore this file, and not track it: add it to .gitignore",
        ));
    }
    reserve(context, record, &labels(file))?;
    context.events.step(
        "env-file",
        &format!("writing the workspace's block of {path}"),
    );
    let block = block(file, record);
    place::replace(&record.worktree, path, |old| with_block(old, &block))
        .map_err(|e| runtime(format!("cannot write {path}: {e}")).detail("path", path))
}

/// Ports already kept stay the same: something may listen on them.
fn reserve(
    context: &Context<'_>,
    record: &mut Record,
    labels: &BTreeSet<String>,
) -> Result<(), ContractError> {
    if labels.len() > MAX_PORTS {
        return Err(ContractError::new(
            ErrorCode::NotConfigured,
            format!("workspace.env_file: {MAX_PORTS} ports at most for one workspace"),
        ));
    }
    let known = |ports: &BTreeMap<String, u16>| labels.iter().eq(ports.keys());
    if known(&record.ports) {
        return Ok(());
    }
    // Until it is stored: another `up` must not choose the same.
    let _environment = context.store.lock_environment()?;
    let stored = context.store.load_all()?;
    let others = stored.records.iter().filter(|r| r.slug != record.slug);
    let taken = others.flat_map(|r| r.ports.values().copied()).collect();
    record.ports = choose(&record.ports, labels, taken, is_free).ok_or_else(|| {
        runtime(format!(
            "no free port left between {} and {}",
            PORTS.start(),
            PORTS.end()
        ))
    })?;
    context.store.save(record)
}

fn choose(
    kept: &BTreeMap<String, u16>,
    labels: &BTreeSet<String>,
    mut taken: BTreeSet<u16>,
    is_free: impl Fn(u16) -> bool,
) -> Option<BTreeMap<String, u16>> {
    taken.extend(kept.values());
    let mut free = PORTS.filter(|port| !taken.contains(port) && is_free(*port));
    labels
        .iter()
        .map(|label| {
            let port = kept.get(label).copied().or_else(|| free.next())?;
            Some((label.clone(), port))
        })
        .collect()
}

/// Nothing listens there, on any address. What another program takes later is not seen.
fn is_free(port: u16) -> bool {
    let in_use = |bound: std::io::Result<TcpListener>| {
        bound.is_err_and(|e| e.kind() == std::io::ErrorKind::AddrInUse)
    };
    // One after the other: on Linux the second address also covers the first.
    !in_use(TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)))
        && !in_use(TcpListener::bind((Ipv6Addr::UNSPECIFIED, port)))
}

/// What stands between braces, and the text around: `Err` is a placeholder. The schema has
/// refused any other brace.
fn parts(value: &str) -> impl Iterator<Item = Result<&str, &str>> {
    value.split('{').enumerate().flat_map(|(at, piece)| {
        let (inside, text) = match at {
            0 => (None, piece),
            _ => match piece.split_once('}') {
                Some((inside, text)) => (Some(inside), text),
                None => (None, piece),
            },
        };
        inside.map(Err).into_iter().chain([Ok(text)])
    })
}

fn labels(file: &EnvFile) -> BTreeSet<String> {
    file.variables
        .values()
        .flat_map(|value| parts(value))
        .filter_map(|part| part.err()?.strip_prefix("port:").map(str::to_string))
        .collect()
}

fn fill(value: &str, record: &Record) -> String {
    let url = record.url.as_deref().unwrap_or_default();
    parts(value)
        .map(|part| match part {
            Ok(text) => text.to_string(),
            Err("slug") => record.slug.clone(),
            Err("name") => format!("ws-{}", record.slug),
            Err("host") => route::host_in(url).to_string(),
            Err("url") => url.to_string(),
            Err(other) => other
                .strip_prefix("port:")
                .and_then(|label| record.ports.get(label))
                .map(ToString::to_string)
                .unwrap_or_default(),
        })
        .collect()
}

/// As every reader of such files, shells included, takes it literally. The schema has refused
/// quotes, backslashes and line endings.
fn quoted(value: String) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_./:@%+,=".contains(c);
    match value.chars().all(plain) {
        true => value,
        false => format!("'{value}'"),
    }
}

fn block(file: &EnvFile, record: &Record) -> String {
    let lines: String = file
        .variables
        .iter()
        .map(|(name, value)| format!("{name}={}\n", quoted(fill(value, record))))
        .collect();
    format!("{BEGIN}\n{lines}{END}\n")
}

/// `old` with the block at its place, or at the end. The rest is kept as it is.
fn with_block(old: &str, block: &str) -> Result<String, &'static str> {
    let mut before = String::new();
    let mut after = String::new();
    let mut inside = false;
    let mut found = false;
    for line in old.split_inclusive('\n') {
        match line.trim_end() {
            BEGIN if !found => (inside, found) = (true, true),
            END if inside => inside = false,
            _ if inside => {}
            _ if found => after.push_str(line),
            _ => before.push_str(line),
        }
    }
    if inside {
        return Err("the block of Spillway has no end line: remove it from the file");
    }
    if !before.is_empty() && !before.ends_with('\n') {
        before.push('\n');
    }
    Ok(before + block + &after)
}

#[cfg(unix)]
mod place {
    use std::fs::File;
    use std::io::{self, Read, Write};
    use std::os::fd::OwnedFd;
    use std::path::Path;

    use rustix::fs::{open, openat, renameat, unlinkat, AtFlags, Mode, OFlags};

    use super::MAX_BYTES;

    /// Replace the text of `worktree/<path>`, a regular file or none, by what `change` makes of
    /// it. Its folders are opened one from the other, no link followed: nothing that moves
    /// meanwhile leads out of the worktree.
    pub fn replace(
        worktree: &Path,
        path: &str,
        change: impl Fn(&str) -> Result<String, &'static str>,
    ) -> io::Result<()> {
        let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
        let flags = OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::RDONLY;
        let mut folder: OwnedFd = open(worktree, flags, Mode::empty())?;
        for part in folders.split('/').filter(|p| !p.is_empty()) {
            folder = openat(&folder, part, flags, Mode::empty())?;
        }
        let (old, mode) = read(&folder, name)?;
        let new = change(old.as_deref().unwrap_or_default()).map_err(io::Error::other)?;
        if old.as_deref() == Some(new.as_str()) {
            return Ok(());
        }
        let temporary = format!("{name}.{}.tmp", std::process::id());
        let _ = unlinkat(&folder, &temporary, AtFlags::empty());
        let flags = OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC;
        let written = openat(&folder, &temporary, flags, Mode::RUSR | Mode::WUSR)
            .and_then(|file| rustix::fs::fchmod(&file, mode).map(|()| file))
            .map_err(io::Error::from)
            .and_then(|file| File::from(file).write_all(new.as_bytes()))
            .and_then(|()| Ok(renameat(&folder, &temporary, &folder, name)?));
        if written.is_err() {
            let _ = unlinkat(&folder, &temporary, AtFlags::empty());
        }
        written
    }

    /// The text, `None` without a file, and the mode to keep: for a new file, its owner's only.
    fn read(folder: &OwnedFd, name: &str) -> io::Result<(Option<String>, Mode)> {
        let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC | OFlags::RDONLY;
        let file = match openat(folder, name, flags, Mode::empty()) {
            Ok(file) => File::from(file),
            Err(rustix::io::Errno::NOENT) => return Ok((None, Mode::RUSR | Mode::WUSR)),
            Err(rustix::io::Errno::LOOP) => return Err(io::Error::other("it is a link")),
            Err(error) => return Err(error.into()),
        };
        let about = file.metadata()?;
        if !about.is_file() {
            return Err(io::Error::other("not a regular file"));
        }
        let mut text = String::new();
        file.take(MAX_BYTES + 1).read_to_string(&mut text)?;
        if text.len() as u64 > MAX_BYTES {
            return Err(io::Error::other(format!("larger than {MAX_BYTES} bytes")));
        }
        let mode = std::os::unix::fs::PermissionsExt::mode(&about.permissions());
        let kept = Mode::RWXU | Mode::RWXG | Mode::RWXO;
        Ok((Some(text), Mode::from_raw_mode(mode) & kept))
    }
}

#[cfg(not(unix))]
mod place {
    use std::io;
    use std::path::Path;

    pub fn replace(
        _: &Path,
        _: &str,
        _: impl Fn(&str) -> Result<String, &'static str>,
    ) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::{symlink, PermissionsExt};

    use super::*;

    fn file(variables: &[(&str, &str)]) -> EnvFile {
        EnvFile {
            path: ".env".into(),
            variables: variables
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        }
    }

    fn set(labels: &[&str]) -> BTreeSet<String> {
        labels.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn placeholders_are_filled_and_values_quoted_when_needed() {
        let mut record = Record::new("demo-x", "demo", "x", "/w".into());
        record.url = Some("https://demo-x.dev.example.com".into());
        record.ports = [("db".to_string(), 20001), ("web".to_string(), 20002)].into();
        let file = file(&[
            ("A", "{name}"),
            ("B", "postgres://localhost:{port:db}/{slug}?x=1&y=$2"),
            ("C", "{host}:{port:web}{port:db}"),
            ("D", "{url}"),
            ("E", ""),
        ]);
        assert_eq!(labels(&file), set(&["db", "web"]));
        assert_eq!(
            block(&file, &record),
            format!(
                "{BEGIN}\nA=ws-demo-x\nB='postgres://localhost:20001/demo-x?x=1&y=$2'\n\
                 C=demo-x.dev.example.com:2000220001\nD=https://demo-x.dev.example.com\nE=\n{END}\n"
            )
        );
    }

    #[test]
    fn ports_are_kept_and_never_those_of_others_or_in_use() {
        let kept = [("db".to_string(), 20001), ("old".to_string(), 20002)].into();
        let taken = [20000].into();
        let chosen = choose(&kept, &set(&["api", "db", "web"]), taken, |p| p != 20003).unwrap();
        // 20002 was just dropped: something may still listen on it.
        assert_eq!(
            chosen.into_iter().collect::<Vec<_>>(),
            [
                ("api".into(), 20004),
                ("db".into(), 20001),
                ("web".into(), 20005)
            ]
        );
        let none = choose(&BTreeMap::new(), &set(&["a"]), PORTS.collect(), |_| true);
        assert_eq!(none, None);
    }

    #[test]
    fn a_port_someone_listens_on_is_not_free() {
        // Another test, or a child it is starting, may hold the port again: try others.
        let freed = (0..10).any(|_| {
            let local = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let port = local.local_addr().unwrap().port();
            assert!(!is_free(port));
            drop(local);
            is_free(port)
        });
        assert!(freed);
    }

    #[test]
    fn only_the_block_is_replaced() {
        let block = format!("{BEGIN}\nA=1\n{END}\n");
        assert_eq!(with_block("", &block).unwrap(), block);
        let first = with_block("X=1", &block).unwrap();
        assert_eq!(first, format!("X=1\n{block}"));
        let next = format!("{BEGIN}\nB=2\n{END}\n");
        let second = with_block(&format!("{first}Y=2\n"), &next).unwrap();
        assert_eq!(second, format!("X=1\n{next}Y=2\n"));
        // Without its end, what follows could be the person's.
        assert!(with_block(&format!("{BEGIN}\nA=1\nX=1\n"), &block).is_err());
    }

    #[test]
    fn the_file_is_replaced_in_the_worktree_only() {
        let dir = tempfile::tempdir().unwrap();
        let (wt, out) = (dir.path().join("wt"), dir.path().join("out"));
        fs::create_dir_all(wt.join("app")).unwrap();
        fs::create_dir(&out).unwrap();
        let add = |old: &str| Ok(format!("{old}x"));
        for path in [".env", "app/.env"] {
            place::replace(&wt, path, add).unwrap();
            let mode = fs::metadata(wt.join(path)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        // What the project's own file has is kept.
        fs::set_permissions(wt.join(".env"), fs::Permissions::from_mode(0o644)).unwrap();
        place::replace(&wt, ".env", add).unwrap();
        assert_eq!(fs::read_to_string(wt.join(".env")).unwrap(), "xx");
        let mode = fs::metadata(wt.join(".env")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o644);

        fs::write(out.join("secret"), "s").unwrap();
        symlink(&out, wt.join("away")).unwrap();
        symlink(out.join("secret"), wt.join("link")).unwrap();
        for path in ["away/.env", "link", "missing/.env", "app"] {
            assert!(place::replace(&wt, path, add).is_err(), "{path}");
        }
        assert_eq!(fs::read_to_string(out.join("secret")).unwrap(), "s");
        assert_eq!(fs::read_dir(&out).unwrap().count(), 1);
        // No temporary file is left behind.
        assert_eq!(fs::read_dir(&wt).unwrap().count(), 4);
    }
}
