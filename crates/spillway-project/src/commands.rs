//! `init`, `sync`, `upgrade`, `fetch` and `prune`: the commands that change a project or the cache.
//! All but the last may use the network. They never commit, push or stage anything.

use std::collections::HashSet;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use semver::Version;
use serde_json::{json, Map, Value};
use spillway_common::release::ReleaseKey;
use spillway_project::brief::to_toml;
use spillway_project::definition::{upgrade_tree, MAX_BYTES as MAX_DEFINITION};

use crate::cache::{self, Cache, ReleaseSource};
use crate::check;
use crate::cli::Args;
use crate::files::{self, Change};
use crate::fingerprint;
use crate::git;
use crate::launcher::{self, Plan};
use crate::lock::{exact_version, Header, Lock};
use crate::managed::{self, Embedded, HOOKS_DIR, INSTALLED_HOOKS};
use crate::output::{self, Problem, CONTRACT};
use crate::paths::{DEFINITION, LOCK};
use crate::release::{curl, GitHub, Http, Signed};
use crate::signature;
use crate::tree::{CommitTree, Entry, Tree, WorkTree};

/// What the commands take from the machine; replaced in tests.
struct Context<'a> {
    own: Version,
    dispatched: bool,
    target: String,
    cache: &'a dyn Fn() -> Result<Cache, Problem>,
    http: &'a dyn Http,
    /// The release key of this machine, when one is configured.
    key: &'a dyn Fn() -> Result<Option<ReleaseKey>, Problem>,
    quiet: bool,
}

#[derive(Debug)]
enum Outcome {
    /// Another version runs the command.
    HandOver {
        binary: PathBuf,
        version: Version,
        args: Vec<OsString>,
    },
    Done(Done),
}

#[derive(Debug, Default)]
struct Done {
    /// Success lines, without the leading `ok: `.
    lines: Vec<String>,
    warnings: Vec<String>,
    data: Map<String, Value>,
    /// What the command could not finish, after what it did: the command fails.
    failure: Option<Problem>,
}

impl Done {
    fn list(&mut self, verb: &str, paths: Vec<String>) {
        for p in &paths {
            self.lines.push(format!("{verb} {p}"));
        }
        self.data.insert(verb.into(), json!(paths));
    }
}

type Failure = Vec<Problem>;

pub fn run(command: &str, args: &Args, raw: &[OsString]) -> u8 {
    let context = Context {
        own: Version::parse(spillway_common::version()).expect("the workspace version is semver"),
        dispatched: std::env::var_os(launcher::DISPATCHED).is_some(),
        target: cache::target(),
        cache: &cache::on_this_machine,
        http: &curl(),
        key: &|| signature::load(&signature::key_files()),
        quiet: args.quiet,
    };
    match execute(&context, command, args, raw) {
        Ok(Outcome::HandOver {
            binary,
            version,
            args: forwarded,
        }) => launcher::start(&binary, &version, &forwarded)
            .unwrap_or_else(|p| output::print_failure(&p, args.json)),
        Ok(Outcome::Done(done)) => print_done(done, args),
        Err(problems) => print_problems(command, problems, args.json),
    }
}

fn print_done(mut done: Done, args: &Args) -> u8 {
    let failure = done.failure.take();
    if args.json {
        if let Some(p) = &failure {
            return output::print_failure(p, true);
        }
        if !done.warnings.is_empty() {
            done.data.insert("warnings".into(), json!(done.warnings));
        }
        let envelope = json!({"ok": true, "contract": CONTRACT, "data": done.data});
        output::out(&envelope.to_string());
        return 0;
    }
    for w in &done.warnings {
        output::err(&output::plain(&format!("warning: {w}")));
    }
    if !args.quiet {
        for l in &done.lines {
            output::out(&output::plain(&format!("ok: {l}")));
        }
    }
    failure.map_or(0, |p| output::print_failure(&p, false))
}

fn print_problems(command: &str, mut problems: Failure, json: bool) -> u8 {
    if problems.len() == 1 {
        return output::print_failure(&problems[0], json);
    }
    problems.sort_by(|a, b| (&a.path, &a.code).cmp(&(&b.path, &b.code)));
    let status = problems
        .iter()
        .map(|p| output::exit_status(&p.code))
        .max()
        .unwrap_or(1);
    let summary = format!("{command} failed: {} problems.", problems.len());
    if json {
        let list: Vec<_> = problems.iter().map(Problem::to_json).collect();
        let envelope = json!({"ok": false, "contract": CONTRACT, "error": {
            "code": format!("{command}_failed"), "message": summary,
            "details": {"problems": list},
        }});
        output::out(&envelope.to_string());
    } else {
        for p in &problems {
            output::err(&p.render());
        }
        output::err(&summary);
    }
    status
}

fn execute(cx: &Context, command: &str, args: &Args, raw: &[OsString]) -> Result<Outcome, Failure> {
    // An option this version does not know may be known by the version that will run the command.
    let strict = || args.strict().map_err(|p| vec![p]);
    match command {
        "init" => init(cx, args, raw, &strict),
        "sync" => sync(cx, args, raw, &strict),
        "upgrade" => upgrade(cx, args, raw, &strict),
        "fetch" => {
            strict()?;
            fetch_pinned(cx, args).map_err(|p| vec![p])
        }
        _ => {
            strict()?;
            prune(cx, args)
        }
    }
}

type Strict<'a> = dyn Fn() -> Result<(), Failure> + 'a;

fn project_root(args: &Args) -> Result<PathBuf, Problem> {
    let dir = args.project_dir.as_deref().unwrap_or(".".as_ref());
    git::project_root(Path::new(dir))
}

/// The version an option asks for: an exact number, or `latest`. `None` stands for `latest`.
fn requested(cx: &Context, option: &str, value: Option<&str>) -> Result<Option<Version>, Problem> {
    let example = format!("For example: {option} {} or {option} latest.", cx.own);
    match value {
        None => Err(Problem::usage(format!("Option {option} is required.")).fix(example)),
        Some("latest") => Ok(None),
        Some(v) => exact_version(v).map(Some).ok_or_else(|| {
            Problem::usage(format!("'{v}' is not an exact version or 'latest'.")).fix(example)
        }),
    }
}

/// The same command line, with the alias replaced by the number: the next binary must not resolve
/// it again.
fn pin(raw: &[OsString], option: &str, version: &Version) -> Vec<OsString> {
    let mut args = Vec::with_capacity(raw.len());
    let mut value_follows = false;
    for arg in raw {
        if value_follows {
            args.push(version.to_string().into());
        } else if arg.to_str() == Some(&format!("{option}=latest")) {
            args.push(format!("{option}={version}").into());
        } else {
            args.push(arg.clone());
        }
        value_follows = !value_follows && arg == option;
    }
    args
}

fn progress(cx: &Context, message: String) {
    if !cx.quiet {
        output::err(&message);
    }
}

fn say_unsigned(cx: &Context) {
    let files: Vec<_> = signature::key_files()
        .iter()
        .map(|f| f.display().to_string())
        .collect();
    let files = files.join(" or ");
    progress(
        cx,
        format!("No release key in {files}: the signature of the release is not checked."),
    );
}

/// The releases, for the version a lock pins. A download that nothing but that lock vouches for
/// is said.
struct Pinned<'a> {
    cx: &'a Context<'a>,
    releases: GitHub<'a>,
}

impl ReleaseSource for Pinned<'_> {
    fn binary(&self, version: &Version, target: &str, out: &mut dyn Write) -> io::Result<()> {
        // A key that cannot be used stopped the command before.
        if matches!((self.cx.key)(), Ok(None)) {
            say_unsigned(self.cx);
        }
        self.releases.binary(version, target, out)
    }

    fn signed(&self, version: &Version, key: &ReleaseKey) -> Result<Signed, Problem> {
        self.releases.signed(version, key)
    }
}

/// Who runs a command of the project, downloaded when it is not in the cache.
fn plan(cx: &Context, header: &Header) -> Result<Plan, Problem> {
    let source = Pinned {
        cx,
        releases: GitHub(cx.http),
    };
    launcher::plan(
        &cx.own,
        cx.dispatched,
        header,
        cx.cache,
        &cx.target,
        Some(&source),
        cx.key,
    )
}

/// The checksums of the release, signed when a key is configured, with its binary for this
/// machine checked and in the cache.
fn fetch(cx: &Context, version: &Version) -> Result<(Header, PathBuf), Problem> {
    progress(cx, format!("Fetching Spillway {version}."));
    let key = (cx.key)()?;
    if key.is_none() {
        say_unsigned(cx);
    }
    let github = GitHub(cx.http);
    let (checksums, signed) = github.checksums(version, key.as_ref())?;
    let sha256 = checksums.get(&cx.target).ok_or_else(|| {
        Problem::error(
            "version_not_installed",
            "",
            format!(
                "Spillway {version} has no binary for this machine ({}).",
                cx.target
            ),
        )
    })?;
    let cache = (cx.cache)()?;
    let binary = cache.find_or_install(version, &cx.target, sha256, &github)?;
    if let Some(signed) = &signed {
        cache.keep(version, signed)?;
    }
    let header = Header {
        version: version.clone(),
        checksums,
    };
    Ok((header, binary))
}

/// Hand the command over to `version`, fetched first.
fn delegate(cx: &Context, version: Version, args: Vec<OsString>) -> Result<Outcome, Failure> {
    if cx.dispatched {
        return Err(vec![Problem::error(
            "version_not_installed",
            "",
            format!(
                "the binary started for Spillway {version} is {} ({} is set).",
                cx.own,
                launcher::DISPATCHED
            ),
        )]);
    }
    let (_, binary) = fetch(cx, &version).map_err(|p| vec![p])?;
    Ok(Outcome::HandOver {
        binary,
        version,
        args,
    })
}

fn init(cx: &Context, args: &Args, raw: &[OsString], strict: &Strict) -> Result<Outcome, Failure> {
    let wanted = requested(cx, "--version", args.version.as_deref()).map_err(|p| vec![p])?;
    let root = project_root(args).map_err(|p| vec![p])?;
    refuse_adopted(&root)?;
    let version = match wanted {
        Some(v) => v,
        None => GitHub(cx.http).latest().map_err(|p| vec![p])?,
    };
    if version != cx.own {
        let args = pin(raw, "--version", &version);
        return delegate(cx, version, args);
    }
    strict()?;

    let tree = WorkTree { root: root.clone() };
    let conflicts: Vec<_> = managed::SET
        .iter()
        .filter_map(|f| conflict(&tree, f).transpose())
        .map(|r| r.unwrap_or_else(|p| p))
        .collect();
    if !conflicts.is_empty() {
        return Err(conflicts);
    }
    let (header, _) = fetch(cx, &version).map_err(|p| vec![p])?;
    let lock = Lock {
        header,
        managed_files: managed::SET.iter().map(Embedded::entry).collect(),
    };
    let changes: Vec<_> = managed::SET.iter().map(change).collect();
    commit(&root, &changes, &lock)?;

    let mut done = Done::default();
    done.data
        .insert("version".into(), json!(version.to_string()));
    let mut created: Vec<_> = changes.into_iter().map(|c| c.path).collect();
    created.push(LOCK.into());
    created.sort();
    done.list("created", created);
    hook(&root, &mut done);
    done.lines.push(format!(
        "Spillway {version} adopted. Next: produce the definition with 'spillway-project \
         brief prompt' and 'spillway-project brief import', review the changes, commit them."
    ));
    if cfg!(windows) {
        done.lines.push(format!(
            "Before committing, mark the hook executable: git add --chmod=+x {HOOKS_DIR}/pre-push"
        ));
    }
    Ok(Outcome::Done(done))
}

/// Refuse a project that already has a lock, or still has the submodule.
fn refuse_adopted(root: &Path) -> Result<(), Failure> {
    if root.join(LOCK).symlink_metadata().is_ok() {
        return Err(vec![Problem::error(
            "already_initialised",
            LOCK,
            "this project already uses Spillway.",
        )
        .fix("Run 'spillway-project sync' or 'spillway-project upgrade'.")]);
    }
    let found: Vec<_> = git::submodules(root)
        .map_err(|p| vec![p])?
        .into_iter()
        .filter(|(_, url)| is_spillway(url))
        .map(|(path, _)| {
            Problem::error(
                "submodule_present",
                &path,
                "the Spillway submodule is still there.",
            )
            .fix(
                "Run 'git submodule deinit -f <path>', 'git rm <path>', delete \
                 .git/modules/<path>, commit, then run init again.",
            )
        })
        .collect();
    if found.is_empty() {
        Ok(())
    } else {
        Err(found)
    }
}

fn is_spillway(url: &str) -> bool {
    let url = url.trim_end_matches('/').to_ascii_lowercase();
    let url = url.strip_suffix(".git").unwrap_or(&url);
    url.ends_with("julien-lachaux/spillway")
}

/// The problem of writing `file` where something else already is.
fn conflict(tree: &WorkTree, file: &Embedded) -> Result<Option<Problem>, Problem> {
    let same = match tree.read(file.path, check::MAX_MANAGED)? {
        Entry::Missing => true,
        Entry::File(c) => fingerprint::of_text(&c) == Some(file.sha256()),
        Entry::NotAFile | Entry::TooLarge => false,
    };
    Ok((!same).then(|| {
        Problem::error(
            "path_conflict",
            file.path,
            "something else is already there.",
        )
        .fix("Move it away, then run the command again.")
    }))
}

fn change(file: &Embedded) -> Change {
    Change {
        path: file.path.into(),
        content: Some(file.content.into()),
        executable: file.executable,
    }
}

/// Write the files, then the lock last; undo the files if the lock cannot be written.
fn commit(root: &Path, changes: &[Change], lock: &Lock) -> Result<bool, Failure> {
    let undo = files::apply(root, changes).map_err(|p| vec![p])?;
    match lock.write(root) {
        Ok(written) => Ok(written),
        Err(p) => {
            undo.restore();
            Err(vec![p])
        }
    }
}

/// Install the managed hook in the clone's Git directory and point Git at it, when that switches
/// nothing else off. Every work tree of the clone then runs the same file, whatever is checked
/// out. A clone that relies on Spillway's hook and cannot get it fails the command; where the
/// project runs its own hooks, it is a warning.
fn hook(root: &Path, done: &mut Done) {
    // What Git was told to run before anything changes here.
    let folder = git::common_dir(root).map(|c| c.join(INSTALLED_HOOKS));
    let relied_on = git::hooks_path(root)
        .ok()
        .flatten()
        .filter(|p| is_spillways(root, folder.as_deref().unwrap_or(Path::new("")), p));
    let why = match install_hook(root) {
        Ok(None) => {
            let left = project_hooks(root);
            if !left.is_empty() {
                done.warnings.push(format!(
                    "Git no longer runs hooks from {HOOKS_DIR}, so these do not run: {}.",
                    left.join(", ")
                ));
            }
            return;
        }
        Ok(Some(why)) if relied_on.is_none() => {
            done.warnings.push(format!(
                "{why}: Git was left as it is. Add a pre-push step that runs 'spillway-project \
                 check --rev <commit>' (see docs/en/spillway-project.md)."
            ));
            return;
        }
        Ok(Some(why)) => format!("{why}."),
        Err(p) if p.path.is_empty() => p.message,
        Err(p) => format!("{} in the Git directory: {}", p.path, p.message),
    };
    let Some(value) = relied_on else {
        done.warnings.push(format!(
            "the pre-push hook is not installed: {why} Fix this, then run \
             'spillway-project sync'."
        ));
        return;
    };
    let meanwhile = if root.join(&value) == root.join(HOOKS_DIR) {
        " Until then Git runs the file of the work tree."
    } else {
        ""
    };
    done.failure = Some(
        Problem::error(
            "hook_not_installed",
            "",
            format!(
                "core.hooksPath is '{}', and the pre-push hook cannot be installed: {why}{meanwhile}",
                value.display()
            ),
        )
        .fix("Remove the cause, then run 'spillway-project sync'."),
    );
}

/// `Some` says why this clone's Git configuration is not Spillway's to change.
fn install_hook(root: &Path) -> Result<Option<String>, Problem> {
    let common = git::common_dir(root)?;
    let folder = common.join(INSTALLED_HOOKS);
    match git::hooks_path(root)? {
        Some(p) if is_spillways(root, &folder, &p) => {}
        Some(p) => return Ok(Some(format!("core.hooksPath is already '{}'", p.display()))),
        None if git::has_local_hooks(root)? => {
            return Ok(Some("this clone already has its own hooks".into()))
        }
        None => {}
    }
    // Refuses a symbolic link, as the folder or as the hook.
    let change = Change {
        path: format!("{INSTALLED_HOOKS}/pre-push"),
        content: Some(managed::PRE_PUSH.into()),
        executable: true,
    };
    files::apply(&common, &[change])?;
    git::set_hooks_path(root, &folder)?;
    Ok(match git::hooks_path(root)? {
        Some(p) if p == folder => None,
        _ => Some("another Git configuration file sets core.hooksPath over the clone's".into()),
    })
}

/// Whether the value of `core.hooksPath` is one that Spillway wrote.
fn is_spillways(root: &Path, folder: &Path, value: &Path) -> bool {
    let value = root.join(value);
    let same = value == folder
        || matches!((value.canonicalize(), folder.canonicalize()), (Ok(a), Ok(b)) if a == b);
    // The former value, or the installed folder of a clone that was moved since.
    same || value == root.join(HOOKS_DIR)
        || (value.ends_with(INSTALLED_HOOKS) && value.symlink_metadata().is_err())
}

/// The hooks the project put beside the managed one.
fn project_hooks(root: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(root.join(HOOKS_DIR)) else {
        return Vec::new();
    };
    let mut names: Vec<_> = entries
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n != "pre-push" && !n.ends_with(".sample"))
        .collect();
    names.sort();
    names
}

/// The text and header of the project's lock.
fn pinned(root: &Path) -> Result<(String, Header), Problem> {
    let tree = WorkTree {
        root: root.to_path_buf(),
    };
    let text = check::read_lock(&tree)?;
    let header = Header::parse(&text)?;
    Ok((text, header))
}

fn sync(cx: &Context, args: &Args, raw: &[OsString], strict: &Strict) -> Result<Outcome, Failure> {
    let root = project_root(args).map_err(|p| vec![p])?;
    let (text, header) = pinned(&root).map_err(|p| vec![p])?;
    let plan = plan(cx, &header).map_err(|p| vec![p])?;
    if let Plan::Start(binary) = plan {
        return Ok(Outcome::HandOver {
            binary,
            version: header.version,
            args: raw.to_vec(),
        });
    }
    strict()?;

    let old = Lock::parse(&text).map_err(|p| vec![p])?;
    let listed: HashSet<_> = old
        .managed_files
        .iter()
        .map(|f| f.path.to_lowercase())
        .collect();
    let tree = WorkTree { root: root.clone() };
    let mut changes = Vec::new();
    let mut conflicts = Vec::new();
    for file in managed::SET {
        let entry = tree
            .read(file.path, check::MAX_MANAGED)
            .map_err(|p| vec![p])?;
        let intact = matches!(&entry, Entry::File(c) if fingerprint::of_text(c) == Some(file.sha256()))
            && (!file.executable || files::is_executable(&root.join(file.path)));
        if intact {
            continue;
        }
        // A file the lock does not list belongs to the project.
        if entry != Entry::Missing && !listed.contains(&file.path.to_lowercase()) {
            conflicts.extend(conflict(&tree, file).map_err(|p| vec![p])?);
            continue;
        }
        changes.push(change(file));
    }
    if !conflicts.is_empty() {
        return Err(conflicts);
    }
    let lock = Lock {
        header: old.header.clone(),
        managed_files: managed::SET.iter().map(Embedded::entry).collect(),
    };
    let lock_differs = lock != old;
    if lock_differs {
        commit(&root, &changes, &lock)?;
    } else {
        files::apply(&root, &changes).map_err(|p| vec![p])?;
    }

    let mut done = Done::default();
    done.data
        .insert("version".into(), json!(lock.header.version.to_string()));
    let mut restored: Vec<_> = changes.into_iter().map(|c| c.path).collect();
    if lock_differs {
        restored.push(LOCK.into());
    }
    restored.sort();
    done.list("restored", restored);
    if done.lines.is_empty() {
        done.lines.push("nothing to restore.".into());
    }
    for f in &old.managed_files {
        if !managed::SET.iter().any(|m| m.path == f.path) {
            done.warnings.push(format!(
                "{}: not managed by this version: left in place, removed from the lock.",
                f.path
            ));
        }
    }
    hook(&root, &mut done);
    Ok(Outcome::Done(done))
}

fn upgrade(
    cx: &Context,
    args: &Args,
    raw: &[OsString],
    strict: &Strict,
) -> Result<Outcome, Failure> {
    if args.list {
        strict()?;
        return list(cx, args);
    }
    let wanted = requested(cx, "--to", args.to.as_deref()).map_err(|p| vec![p])?;
    let root = project_root(args).map_err(|p| vec![p])?;
    let (text, header) = pinned(&root).map_err(|p| vec![p])?;
    let from = header.version;
    let to = match wanted {
        Some(v) => v,
        None => GitHub(cx.http).latest().map_err(|p| vec![p])?,
    };
    if to < from {
        return Err(vec![Problem::error(
            "downgrade_refused",
            LOCK,
            format!("the project pins Spillway {from}, newer than {to}."),
        )
        .fix("To go back, revert the upgrade commit.")]);
    }
    if to == from {
        strict()?;
        let mut done = Done::default();
        done.data.insert("version".into(), json!(to.to_string()));
        done.lines.push(format!("already at Spillway {to}."));
        return Ok(Outcome::Done(done));
    }
    // The new managed set and the migrations are inside the target binary.
    if to != cx.own {
        let args = pin(raw, "--to", &to);
        return delegate(cx, to, args);
    }
    strict()?;

    let old = Lock::parse(&text).map_err(|p| vec![p])?;
    let tree = WorkTree { root: root.clone() };
    let drift: Vec<_> = old
        .managed_files
        .iter()
        .filter_map(|f| check::managed_file(&tree, f, &from.to_string()))
        .collect();
    if !drift.is_empty() {
        return Err(drift);
    }
    refuse_uncommitted(&root, &old)?;

    let previous = |path: &str| old.managed_files.iter().find(|f| f.path == path);
    let mut changes = Vec::new();
    let (mut added, mut changed, mut removed) = (Vec::new(), Vec::new(), Vec::new());
    let mut problems = Vec::new();
    for file in managed::SET {
        match previous(file.path) {
            None => {
                problems.extend(conflict(&tree, file).map_err(|p| vec![p])?);
                added.push(file.path.to_string());
            }
            Some(f) if f.sha256 != file.sha256() => changed.push(file.path.to_string()),
            Some(_) => continue,
        }
        changes.push(change(file));
    }
    for f in &old.managed_files {
        if managed::SET.iter().any(|m| m.path == f.path) {
            continue;
        }
        if !managed::removable(&f.path) {
            problems.push(
                Problem::error(
                    "lock_mismatch",
                    &f.path,
                    "the lock lists a file that Spillway cannot manage, so it is not removed.",
                )
                .fix("Restore the lock from Git: it is never edited by hand."),
            );
            continue;
        }
        removed.push(f.path.clone());
        changes.push(Change {
            path: f.path.clone(),
            content: None,
            executable: false,
        });
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    let migration = migrate(&tree)?;
    let (header, _) = fetch(cx, &to).map_err(|p| vec![p])?;
    let lock = Lock {
        header,
        managed_files: managed::SET.iter().map(Embedded::entry).collect(),
    };
    let mut done = Done::default();
    done.data
        .insert("previous_version".into(), json!(from.to_string()));
    done.data.insert("version".into(), json!(to.to_string()));
    done.lines.push(format!("{from} -> {to}"));
    if let Some(m) = migration {
        done.lines
            .push(format!("definition migrated from schema {}", m.summary));
        done.data.insert("definition".into(), json!(m.summary));
        for q in m.undecided {
            done.warnings
                .push(format!("{DEFINITION}: to be decided: {q}"));
        }
        changes.push(m.change);
    }
    commit(&root, &changes, &lock)?;
    done.list("added", added);
    done.list("changed", changed);
    done.list("removed", removed);
    hook(&root, &mut done);
    done.lines
        .push("Review the changes, then commit them.".into());
    Ok(Outcome::Done(done))
}

/// `upgrade --list`: what is published, and which one the project pins. Changes nothing.
fn list(cx: &Context, args: &Args) -> Result<Outcome, Failure> {
    let root = project_root(args).map_err(|p| vec![p])?;
    let (_, header) = pinned(&root).map_err(|p| vec![p])?;
    let versions = GitHub(cx.http).stable().map_err(|p| vec![p])?;
    let mut done = Done::default();
    done.data
        .insert("pinned".into(), json!(header.version.to_string()));
    let names: Vec<_> = versions.iter().map(Version::to_string).collect();
    done.data.insert("versions".into(), json!(names));
    for v in &versions {
        let mark = if *v == header.version {
            " (pinned)"
        } else {
            ""
        };
        done.lines.push(format!("{v}{mark}"));
    }
    if versions.is_empty() {
        done.lines.push("no stable release is published.".into());
    }
    Ok(Outcome::Done(done))
}

/// The upgrade diff must contain only the upgrade.
fn refuse_uncommitted(root: &Path, old: &Lock) -> Result<(), Failure> {
    let mut paths = vec![LOCK];
    paths.extend(old.managed_files.iter().map(|f| f.path.as_str()));
    if root.join(DEFINITION).symlink_metadata().is_ok() {
        paths.push(DEFINITION);
    }
    let problems: Vec<_> = git::uncommitted(root, &paths)
        .map_err(|p| vec![p])?
        .iter()
        .map(|path| {
            Problem::error(
                "uncommitted_changes",
                path,
                "has changes that are not committed.",
            )
            .fix("Commit or discard them, then run upgrade again.")
        })
        .collect();
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

struct Migration {
    change: Change,
    /// `n to m`.
    summary: String,
    undecided: Vec<String>,
}

/// Bring the definition to the schema of this release. `None` when there is nothing to change.
/// There is one schema version so far, hence no step: an older definition is refused.
fn migrate(tree: &WorkTree) -> Result<Option<Migration>, Failure> {
    let invalid = |why: &str| vec![Problem::error("definition_invalid", DEFINITION, why)];
    let bytes = match tree
        .read(DEFINITION, MAX_DEFINITION as u64)
        .map_err(|p| vec![p])?
    {
        Entry::Missing => return Ok(None),
        Entry::File(bytes) => bytes,
        Entry::NotAFile | Entry::TooLarge => {
            return Err(invalid("must be a regular file of at most 64 KiB."))
        }
    };
    let value: Value = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|t| toml::from_str(t).ok())
        .ok_or_else(|| invalid("is not valid TOML."))?;
    let before = value["schema_version"].as_i64();
    let upgraded = upgrade_tree(DEFINITION, value).map_err(|problems| {
        problems
            .into_iter()
            .map(|p| Problem::error(&p.code, DEFINITION, p.message).fix(p.hint))
            .collect::<Vec<_>>()
    })?;
    if !upgraded.changed {
        return Ok(None);
    }
    let after = &upgraded.tree["schema_version"];
    let undecided = upgraded.tree["open_questions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|q| q["question"].as_str().map(String::from))
        .collect();
    Ok(Some(Migration {
        summary: format!("{} to {after}", before.unwrap_or_default()),
        undecided,
        change: Change {
            path: DEFINITION.into(),
            content: Some(to_toml(&upgraded.tree).into_bytes()),
            executable: false,
        },
    }))
}

/// Only the cache changes: `check`, which never downloads, can then run at the pinned version.
fn fetch_pinned(cx: &Context, args: &Args) -> Result<Outcome, Problem> {
    let root = project_root(args)?;
    let tree: Box<dyn Tree> = match &args.rev {
        Some(rev) => Box::new(CommitTree::new(&root, rev)?),
        None => Box::new(WorkTree { root }),
    };
    let header = Header::parse(&check::read_lock(tree.as_ref())?)?;
    plan(cx, &header)?;
    let version = header.version.to_string();
    let mut done = Done::default();
    done.lines.push(format!("Spillway {version} is ready."));
    done.data.insert("version".into(), json!(version));
    Ok(Outcome::Done(done))
}

/// Keeps the running version and the one the current project pins, if any.
fn prune(cx: &Context, args: &Args) -> Result<Outcome, Failure> {
    let mut keep = vec![cx.own.clone()];
    if let Ok(root) = project_root(args) {
        if root.join(LOCK).symlink_metadata().is_ok() {
            // An unreadable lock stops here: its version might be removed otherwise.
            keep.push(pinned(&root).map_err(|p| vec![p])?.1.version);
        }
    } else if args.project_dir.is_some() {
        project_root(args).map_err(|p| vec![p])?;
    }
    let removed = (cx.cache)()
        .and_then(|c| c.prune(&keep))
        .map_err(|p| vec![p])?;
    let mut done = Done::default();
    done.list("removed", removed.iter().map(Version::to_string).collect());
    if done.lines.is_empty() {
        done.lines.push("nothing to remove.".into());
    }
    Ok(Outcome::Done(done))
}

#[cfg(test)]
mod tests;
