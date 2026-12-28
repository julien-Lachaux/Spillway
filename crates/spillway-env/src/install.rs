//! `spillway-env install`: the binaries of the environment's roles, at one version, from the
//! GitHub releases of Spillway. Root installs them in `/usr/local/bin` on a remote environment,
//! the operator in `~/.local/bin` on a local one.
//!
//! When root put the release key on the machine, the checksums must carry its signature, as for
//! `self-update`. Without a key the checksums alone are checked, and the report says so.
//!
//! Everything is downloaded and checked before anything is replaced. A file that this command did
//! not write is never replaced, and is never run.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::environment::{Kind, Role};
use spillway_common::release::{asset_name, checksums, Curl, Http, DOWNLOADS, KEY_FILE, LICENCES};
use spillway_engine::clean_text;

use crate::local;
use crate::machine::{read_bounded, Machine};
use crate::settings::{self, Settings, Source};
use crate::update::release;
use crate::workspaces::store::write_atomically;

const SYSTEM_DIR: &str = "usr/local/bin";
const SYSTEM_STATE: &str = "var/lib/spillway";
const USER_DIR: &str = ".local/bin";
const USER_STATE: &str = ".local/state/spillway";
/// What was installed here, by name.
const RECORD: &str = "installed.json";
const LOCK: &str = "install.lock";
/// Only its owner can open these: who can open a file can also lock it, or write to it.
#[cfg(unix)]
const OWNER_ONLY: u32 = 0o600;

/// Largest release binary accepted.
const MAX_BINARY: u64 = 512 * 1024 * 1024;
const MAX_TEXT: u64 = 1024 * 1024;
pub const MAX_LICENCES: u64 = 8 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub struct Options {
    version: Version,
    roles: Option<Vec<Role>>,
}

impl Options {
    /// The arguments kept in the call journal.
    pub fn recorded(&self) -> Map<String, Value> {
        let mut args = Map::new();
        args.insert("version".into(), self.version.to_string().into());
        if let Some(roles) = &self.roles {
            args.insert("roles".into(), roles.iter().map(|r| r.as_str()).collect());
        }
        args
    }

    /// What follows `install`. The error is a usage message.
    pub fn parse(rest: &[&str]) -> Result<Self, String> {
        let (mut version, mut roles) = (None, None);
        let mut words = rest.iter();
        while let Some(word) = words.next() {
            let slot = match *word {
                "--version" => &mut version,
                "--roles" => &mut roles,
                other => return Err(format!("unexpected argument {other:?}")),
            };
            let value = words
                .next()
                .ok_or_else(|| format!("{word} needs a value"))?;
            if slot.replace(*value).is_some() {
                return Err(format!("{word} is given twice"));
            }
        }
        let version = version.ok_or("install needs --version <x.y.z>")?;
        // An exact version: never a range, never "latest". It becomes part of a URL.
        let version = Version::parse(version)
            .ok()
            .filter(|v| v.build.is_empty())
            .ok_or("--version: an exact version such as 0.4.0")?;
        let roles = match roles {
            None => None,
            Some(list) => {
                let mut roles = Vec::new();
                for name in list.split(',') {
                    let role = Role::ALL
                        .into_iter()
                        .find(|r| r.as_str() == name)
                        .ok_or("--roles: a list of dev, runner, orchestrator, sensei")?;
                    if !roles.contains(&role) {
                        roles.push(role);
                    }
                }
                Some(roles)
            }
        };
        Ok(Self { version, roles })
    }
}

/// The binaries of an environment with these roles (`spec-spillway-env`, section 13).
fn binaries(roles: &[Role]) -> Vec<&'static str> {
    let has = |role| roles.contains(&role);
    let all = [
        ("spillway-env", true),
        ("spillway-log", true),
        ("spillway-orchestrator", has(Role::Orchestrator)),
        ("spillway-project", has(Role::Sensei) || has(Role::Runner)),
        ("spillway", has(Role::Sensei)),
    ];
    all.iter().filter(|b| b.1).map(|b| b.0).collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Installed {
    version: String,
    sha256: String,
}

type Record = BTreeMap<String, Installed>;

/// Where this account installs, and where it remembers what it did.
struct Target {
    dir: PathBuf,
    state: PathBuf,
    system: bool,
}

fn refused(message: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::NotPermitted, message)
}

fn runtime(message: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::RuntimeError, message)
}

fn cannot(what: &str, path: &Path, e: io::Error) -> ContractError {
    runtime(format!("cannot {what} {}: {e}", path.display()))
}

fn target(machine: &Machine, settings: &Settings) -> Result<Target, ContractError> {
    if machine.is_root() {
        if settings.kind == Kind::Local && settings.source != Source::Missing {
            return Err(refused(
                "this is a local environment: run install without root, as its operator",
            ));
        }
        return Ok(Target {
            dir: machine.path(SYSTEM_DIR),
            state: machine.path(SYSTEM_STATE),
            system: true,
        });
    }
    if settings.kind == Kind::Remote {
        return Err(refused(
            "the binaries of a remote environment belong to root: run install as root",
        ));
    }
    match (machine.in_home(USER_DIR), machine.in_home(USER_STATE)) {
        (Some(dir), Some(state)) => Ok(Target {
            dir,
            state,
            system: false,
        }),
        _ => Err(ContractError::new(
            ErrorCode::NotConfigured,
            "no home folder: set HOME to an absolute path",
        )),
    }
}

/// The declared roles win: `--roles` is for an environment that declares none yet, and may only
/// repeat them afterwards.
fn roles(settings: &Settings, asked: Option<&[Role]>) -> Result<Vec<Role>, ContractError> {
    if settings.is_invalid(settings::ROLES) || matches!(settings.source, Source::Unreadable(..)) {
        return Err(ContractError::new(
            ErrorCode::NotConfigured,
            "the roles of this environment cannot be read: correct the settings file first",
        ));
    }
    match (settings.roles(), asked) {
        (Some(declared), None) => Ok(declared),
        (Some(declared), Some(asked)) => {
            let same = Role::ALL
                .iter()
                .all(|r| declared.contains(r) == asked.contains(r));
            if !same {
                return Err(ContractError::invalid(
                    "--roles: this environment already declares other roles in its settings",
                ));
            }
            Ok(declared)
        }
        (None, Some(asked)) => Ok(asked.to_vec()),
        (None, None) => Err(ContractError::invalid(
            "this environment declares no role yet: give --roles <dev,runner,orchestrator,sensei>",
        )),
    }
}

/// Keep the roles of a first install in the settings, where `setup` and every later install read
/// them. Whether the settings declare them once done.
///
/// Root never creates the file of a remote environment: `bootstrap.sh` does, with other values,
/// and leaves an existing one alone.
fn declare(
    machine: &Machine,
    settings: &Settings,
    roles: &[Role],
    system: bool,
) -> Result<bool, ContractError> {
    if settings.roles().is_some() {
        return Ok(true);
    }
    let values = [(settings::ROLES, names(roles))];
    let written = match &settings.source {
        Source::Read(file) if system => local::write_remote_settings(file, &values),
        _ if system => return Ok(false),
        _ => local::declare(machine, &values),
    };
    written.map(|()| true).map_err(|mut e| {
        e.message = format!(
            "the binaries are installed, but their roles are not declared: {}",
            e.message
        );
        e
    })
}

fn names(roles: &[Role]) -> String {
    let names: Vec<_> = roles.iter().map(|r| r.as_str()).collect();
    names.join(",")
}

/// The target triple of this machine, as release assets name it.
fn triple() -> String {
    let system = if cfg!(target_os = "macos") {
        "apple-darwin"
    } else if cfg!(target_env = "musl") {
        "unknown-linux-musl"
    } else {
        "unknown-linux-gnu"
    };
    format!("{}-{system}", std::env::consts::ARCH)
}

fn hex(hasher: Sha256) -> String {
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A file that keeps the hash of what is written to it, up to a size.
struct Hashed<W> {
    out: W,
    hasher: Sha256,
    left: u64,
}

impl<W: Write> Write for Hashed<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.out.write(buf)?;
        self.left = self
            .left
            .checked_sub(n as u64)
            .ok_or_else(|| io::Error::other("the answer is too large"))?;
        self.hasher.update(&buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

fn hashed<W: Write>(out: W, max: u64) -> Hashed<W> {
    Hashed {
        out,
        hasher: Sha256::default(),
        left: max,
    }
}

fn file_sha256(path: &Path) -> io::Result<String> {
    let mut out = hashed(io::sink(), MAX_BINARY);
    io::copy(&mut File::open(path)?, &mut out)?;
    Ok(hex(out.hasher))
}

fn read_record(state: &Path) -> Result<Record, ContractError> {
    let file = state.join(RECORD);
    match read_bounded(&file, MAX_TEXT) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| {
            runtime(format!(
                "{} is damaged: remove it and the binaries it listed, then install again",
                file.display()
            ))
        }),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Record::new()),
        Err(e) => Err(cannot("read", &file, e)),
    }
}

/// What is at the destination of one binary.
#[derive(Debug, PartialEq, Eq)]
enum Present {
    Nothing,
    /// The very file asked for.
    Same,
    /// A file this command wrote, at an older or equal version.
    Ours,
}

fn present(
    dir: &Path,
    name: &str,
    record: &Record,
    version: &Version,
    wanted: &str,
) -> Result<Present, ContractError> {
    let path = dir.join(name);
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Present::Nothing),
        Err(e) => return Err(cannot("look at", &path, e)),
    };
    let foreign = || {
        refused(format!(
            "{} was not installed by spillway-env install: move it away first",
            path.display()
        ))
    };
    if !meta.is_file() {
        return Err(foreign());
    }
    let sha256 = file_sha256(&path).map_err(|e| cannot("read", &path, e))?;
    let recorded = record.get(name);
    if let Some(installed) = recorded.and_then(|i| Version::parse(&i.version).ok()) {
        if installed > *version {
            return Err(ContractError::new(
                ErrorCode::UpdateRefused,
                format!(
                    "{name} {installed} is installed: install never goes back to {version} \
                     (remove the file first to force it)"
                ),
            ));
        }
    }
    if sha256 == wanted {
        return Ok(Present::Same);
    }
    match recorded {
        Some(installed) if installed.sha256 == sha256 => Ok(Present::Ours),
        _ => Err(foreign()),
    }
}

/// The downloaded binary must run here and be what was asked for.
fn answers_for(file: &Path, name: &str, version: &Version) -> Result<(), ContractError> {
    let output = Command::new(file)
        .arg("--version")
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    let line = format!("{name} {version}");
    match output {
        Ok(o) if o.status.success() && String::from_utf8_lossy(&o.stdout).trim_end() == line => {
            Ok(())
        }
        _ => Err(runtime(format!(
            "the downloaded {name} does not answer as {line:?}: nothing was installed"
        ))),
    }
}

/// Download `name` next to its destination, checked against `sha256`.
fn download(
    http: &dyn Http,
    url: &str,
    file: &Path,
    name: &str,
    sha256: &str,
) -> Result<(), ContractError> {
    // Left by an interrupted install.
    let _ = fs::remove_file(file);
    // Closed to others until the content is checked, whatever the umask.
    let out = owner_only()
        .create_new(true)
        .open(file)
        .map_err(|e| cannot("write", file, e))?;
    let mut out = hashed(out, MAX_BINARY);
    http.get(url, &mut out).map_err(|e| {
        runtime(format!(
            "cannot download {name}: {}",
            clean_text(&e.to_string(), 300)
        ))
    })?;
    if hex(out.hasher) != sha256 {
        return Err(runtime(format!(
            "checksum mismatch for {name}: nothing was installed, report it"
        )));
    }
    #[cfg(unix)]
    out.out
        .set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .map_err(|e| cannot("make executable", file, e))?;
    out.out.sync_all().map_err(|e| cannot("write", file, e))
}

/// Where the third-party licences go for binaries in `dir`: `share/doc/spillway`, beside `bin`.
fn licences_file(dir: &Path) -> PathBuf {
    dir.with_file_name("share")
        .join("doc/spillway")
        .join(LICENCES)
}

/// Write the third-party licences of the binaries in `dir`, readable by every account.
pub fn write_licences(dir: &Path, text: &[u8]) -> Result<(), ContractError> {
    let file = licences_file(dir);
    fs::create_dir_all(file.parent().expect("a file in a folder"))
        .and_then(|()| write_atomically(&file, text, 0o644))
        .map_err(|e| cannot("write", &file, e))
}

/// The third-party licences of a release, unless `dir` already has them.
fn new_licences(
    http: &dyn Http,
    base: &str,
    dir: &Path,
    sha256: &str,
) -> Result<Option<Vec<u8>>, ContractError> {
    if file_sha256(&licences_file(dir)).is_ok_and(|present| present == sha256) {
        return Ok(None);
    }
    let mut text = hashed(Vec::new(), MAX_LICENCES);
    http.get(&format!("{base}/{LICENCES}"), &mut text)
        .map_err(|e| {
            runtime(format!(
                "cannot download {LICENCES}: {}",
                clean_text(&e.to_string(), 300)
            ))
        })?;
    if hex(text.hasher) != sha256 {
        return Err(runtime(format!(
            "checksum mismatch for {LICENCES}: nothing was installed, report it"
        )));
    }
    Ok(Some(text.out))
}

fn owner_only() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, OWNER_ONLY);
    options
}

/// The lock file of an install, closed to other accounts even if an earlier version left it open.
pub fn lock_file(path: &Path) -> io::Result<File> {
    let file = owner_only().create(true).truncate(false).open(path)?;
    #[cfg(unix)]
    file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(OWNER_ONLY))?;
    Ok(file)
}

fn staged(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!(".{name}.new"))
}

fn kept(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!(".{name}.old"))
}

/// Move the staged files into place, or put every previous one back.
fn swap(
    dir: &Path,
    names: &[(&str, bool)],
    record: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let mut done: Vec<(&str, bool)> = Vec::new();
    let result = names
        .iter()
        .try_for_each(|&(name, replaces)| {
            let file = dir.join(name);
            if replaces {
                let _ = fs::remove_file(kept(dir, name));
                fs::hard_link(&file, kept(dir, name))?;
            }
            fs::rename(staged(dir, name), &file)?;
            done.push((name, replaces));
            Ok(())
        })
        .and_then(|()| record());
    for &(name, replaces) in &done {
        if result.is_err() {
            let file = dir.join(name);
            let _ = if replaces {
                fs::rename(kept(dir, name), file)
            } else {
                fs::remove_file(file)
            };
        }
    }
    for &(name, _) in names {
        let _ = fs::remove_file(kept(dir, name));
    }
    result
}

/// What `install` did, for people and for `--json`.
pub struct Report {
    version: Version,
    dir: PathBuf,
    installed: Vec<&'static str>,
    unchanged: Vec<&'static str>,
    /// Installed here earlier, and no role needs them now.
    unneeded: Vec<String>,
    roles: Vec<Role>,
    /// Whether the settings declare these roles.
    declared: bool,
    /// Whether the signature of the release was checked.
    signed: bool,
    /// Where the release key is looked for.
    key_file: PathBuf,
}

impl Report {
    pub fn to_json(&self) -> Value {
        json!({
            "version": self.version.to_string(),
            "dir": self.dir.display().to_string(),
            "installed": self.installed,
            "unchanged": self.unchanged,
            "unneeded": self.unneeded,
            "roles": self.roles.iter().map(|r| r.as_str()).collect::<Vec<_>>(),
            "roles_declared": self.declared,
            "signature": if self.signed { "verified" } else { "not_checked" },
        })
    }

    pub fn to_text(&self) -> String {
        let dir = self.dir.display();
        let mut text = format!("Spillway {} in {dir}\n", self.version);
        text += &if self.signed {
            "signature verified\n".to_string()
        } else {
            let key = self.key_file.display();
            format!("signature not checked: no release key in {key} (checksums only)\n")
        };
        text += &format!("roles      {}\n", names(&self.roles));
        if !self.declared {
            text += &format!(
                "roles not declared: no settings file yet; set {}={} in it once it is there\n",
                settings::ROLES,
                names(&self.roles)
            );
        }
        for name in &self.installed {
            text += &format!("installed  {name}\n");
        }
        for name in &self.unchanged {
            text += &format!("unchanged  {name}\n");
        }
        for name in &self.unneeded {
            text += &format!("not needed by the roles, left in place: {name}\n");
        }
        text
    }
}

/// Held while binaries are replaced, by `install` or by an update.
fn lock_state(state: &Path) -> Result<File, String> {
    let lock = state.join(LOCK);
    let guard = fs::create_dir_all(state)
        .and_then(|()| lock_file(&lock))
        .map_err(|e| format!("cannot write {}: {e}", lock.display()))?;
    guard
        .try_lock()
        .map_err(|_| "an install is running".to_string())?;
    Ok(guard)
}

fn record_in(
    dir: &Path,
    state: &Path,
    mode: u32,
    version: &Version,
    names: &[&str],
) -> Result<(), String> {
    let mut record = read_record(state).map_err(|e| e.message)?;
    for &name in names {
        let file = dir.join(name);
        let sha256 =
            file_sha256(&file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        let installed = Installed {
            version: version.to_string(),
            sha256,
        };
        record.insert(name.to_string(), installed);
    }
    let text = serde_json::to_vec_pretty(&record).expect("a map of strings");
    let file = state.join(RECORD);
    write_atomically(&file, &text, mode)
        .map_err(|e| format!("cannot write {}: {e}", file.display()))
}

/// The lock of a remote environment.
pub fn system_lock(machine: &Machine) -> Result<File, String> {
    lock_state(&machine.path(SYSTEM_STATE))
}

/// Record the binaries the update service has put in place, under [`system_lock`]: without it,
/// `install` would take them for files it did not write.
pub fn record_system(machine: &Machine, version: &Version, names: &[&str]) -> Result<(), String> {
    let dir = machine.path(SYSTEM_DIR);
    record_in(&dir, &machine.path(SYSTEM_STATE), 0o644, version, names)
}

/// Where the operator of a local environment installs, and what is remembered there.
pub struct Local {
    pub dir: PathBuf,
    state: PathBuf,
}

impl Local {
    pub fn of(machine: &Machine) -> Option<Self> {
        Some(Self {
            dir: machine.in_home(USER_DIR)?,
            state: machine.in_home(USER_STATE)?,
        })
    }

    pub fn lock(&self) -> Result<File, String> {
        lock_state(&self.state)
    }

    /// The installed binaries `install` or an update wrote. A file that is not the one recorded
    /// is an error: it is never replaced.
    pub fn ours(&self) -> Result<Vec<&'static str>, ContractError> {
        let record = read_record(&self.state)?;
        let mut found = Vec::new();
        for name in binaries(&Role::ALL) {
            let Some(installed) = record.get(name) else {
                continue;
            };
            let file = self.dir.join(name);
            match fs::symlink_metadata(&file) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(cannot("look at", &file, e)),
                Ok(meta) => {
                    let same = meta.is_file()
                        && file_sha256(&file).map_err(|e| cannot("read", &file, e))?
                            == installed.sha256;
                    if !same {
                        return Err(refused(format!(
                            "{} was changed since it was installed: move it away first",
                            file.display()
                        )));
                    }
                }
            }
            found.push(name);
        }
        Ok(found)
    }

    pub fn record(&self, version: &Version, names: &[&str]) -> Result<(), String> {
        record_in(&self.dir, &self.state, 0o600, version, names)
    }
}

pub fn run(machine: &Machine, options: &Options) -> Result<Report, ContractError> {
    let program = machine
        .program("curl")
        .ok_or_else(|| runtime("curl is not installed"))?;
    let http = Curl {
        program: program.into(),
        user_agent: "spillway-env",
        clean_env: machine.is_root(),
    };
    install(machine, options, &http)
}

fn install(machine: &Machine, options: &Options, http: &dyn Http) -> Result<Report, ContractError> {
    let settings = Settings::load(machine);
    let target = target(machine, &settings)?;
    let roles = roles(&settings, options.roles.as_deref())?;
    if target.system && options.roles.is_some() && roles.contains(&Role::Sensei) {
        return Err(ContractError::invalid(
            "--roles: sensei is the local environment only",
        ));
    }
    let names = binaries(&roles);
    let Target { dir, state, system } = &target;
    let version = &options.version;
    // A key that cannot be used refuses the install before anything is written.
    let key = release::configured_key(machine)
        .map_err(|why| ContractError::new(ErrorCode::NotConfigured, why))?;

    // Root's folders stay readable by every account.
    for folder in [dir, state] {
        fs::create_dir_all(folder).map_err(|e| cannot("create", folder, e))?;
    }
    let lock = state.join(LOCK);
    let guard = lock_file(&lock).map_err(|e| cannot("write", &lock, e))?;
    guard
        .try_lock()
        .map_err(|_| ContractError::new(ErrorCode::Busy, "another install is running"))?;
    let mut record = read_record(state)?;

    let base = format!("{DOWNLOADS}/v{version}");
    let mut list = hashed(Vec::new(), MAX_TEXT);
    http.get(&format!("{base}/checksums.txt"), &mut list)
        .map_err(|e| {
            runtime(format!(
                "cannot download the checksums of Spillway {version}: {}",
                clean_text(&e.to_string(), 300)
            ))
        })?;
    let text = std::str::from_utf8(&list.out).ok();
    if let (Some(key), Some(text)) = (&key, text) {
        let mut signature = hashed(Vec::new(), MAX_TEXT);
        http.get(&format!("{base}/checksums.txt.minisig"), &mut signature)
            .map_err(|e| {
                runtime(format!(
                    "cannot download the signature of Spillway {version}, required by the \
                     release key: {}",
                    clean_text(&e.to_string(), 300)
                ))
            })?;
        let signature = String::from_utf8_lossy(&signature.out);
        key.verify(text, &signature, &version.to_string())
            .map_err(|why| runtime(format!("{why}: nothing was installed, report it")))?;
    }
    let sums = text
        .and_then(checksums)
        .ok_or_else(|| runtime("the checksum file of the release is not valid"))?;

    // Everything that could refuse the install comes before the first download.
    let triple = triple();
    let mut wanted = Vec::new();
    let mut unchanged = Vec::new();
    for &name in &names {
        let asset = asset_name(name, &triple);
        let sha256 = sums.get(&asset).ok_or_else(|| {
            runtime(format!(
                "Spillway {version} publishes no {name} for this machine ({triple})"
            ))
        })?;
        match present(dir, name, &record, version, sha256)? {
            Present::Same => unchanged.push((name, sha256)),
            found => wanted.push((name, asset, sha256, found == Present::Ours)),
        }
    }

    // The release scripts refuse a release without them (scripts/release/assets.sh).
    let licences = match sums.get(LICENCES) {
        Some(sha256) => new_licences(http, &base, dir, sha256)?,
        None => None,
    };
    let fetched = wanted.iter().try_for_each(|(name, asset, sha256, _)| {
        let file = staged(dir, name);
        download(http, &format!("{base}/{asset}"), &file, name, sha256)?;
        answers_for(&file, name, version)
    });
    let written = fetched.and_then(|()| {
        let entry = |sha256: &str| Installed {
            version: version.to_string(),
            sha256: sha256.to_string(),
        };
        for (name, sha256) in &unchanged {
            record.insert((*name).to_string(), entry(sha256));
        }
        for (name, _, sha256, _) in &wanted {
            record.insert((*name).to_string(), entry(sha256));
        }
        let text = serde_json::to_vec_pretty(&record).expect("a map of strings");
        let file = state.join(RECORD);
        let mode = if *system { 0o644 } else { 0o600 };
        let moves: Vec<_> = wanted.iter().map(|w| (w.0, w.3)).collect();
        swap(dir, &moves, || write_atomically(&file, &text, mode))
            .map_err(|e| cannot("install in", dir, e))
    });
    for (name, ..) in &wanted {
        let _ = fs::remove_file(staged(dir, name));
    }
    written?;
    if let Some(text) = &licences {
        write_licences(dir, text)?;
    }
    let declared = declare(machine, &settings, &roles, *system)?;

    Ok(Report {
        roles,
        declared,
        signed: key.is_some(),
        key_file: machine.path(KEY_FILE),
        version: version.clone(),
        dir: dir.clone(),
        installed: wanted.iter().map(|w| w.0).collect(),
        unchanged: unchanged.iter().map(|u| u.0).collect(),
        unneeded: record
            .keys()
            .filter(|name| !names.contains(&name.as_str()) && dir.join(name).is_file())
            .cloned()
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_role_has_its_binaries() {
        let names = |roles: &[Role]| binaries(roles).join(" ");
        assert_eq!(names(&[Role::Dev]), "spillway-env spillway-log");
        assert_eq!(
            names(&[Role::Runner]),
            "spillway-env spillway-log spillway-project"
        );
        assert_eq!(
            names(&[Role::Orchestrator]),
            "spillway-env spillway-log spillway-orchestrator"
        );
        assert_eq!(
            names(&[Role::Sensei, Role::Dev]),
            "spillway-env spillway-log spillway-project spillway"
        );
    }

    #[test]
    fn the_version_is_exact() {
        let parse = |line: &str| {
            let words: Vec<_> = line.split_whitespace().collect();
            Options::parse(&words)
        };
        assert!(parse("--version 1.2.3 --roles dev,runner").is_ok());
        assert!(parse("--version 1.2.3-rc.1").is_ok());
        for bad in [
            "",
            "--version latest",
            "--version 1.2",
            "--version ^1.2.3",
            "--version 1.2.3+build",
            "--version 1.2.3/../x",
            "--version",
            "--version 1.2.3 --version 1.2.3",
            "--version 1.2.3 --roles admin",
            "--version 1.2.3 --roles dev,",
            "--version 1.2.3 --dir /tmp",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_failed_swap_puts_every_previous_file_back() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        fs::write(d.join("a"), "old a").unwrap();
        fs::write(staged(d, "a"), "new a").unwrap();
        fs::write(staged(d, "b"), "new b").unwrap();
        // The record cannot be written: the last step fails.
        let e = swap(d, &[("a", true), ("b", false)], || {
            Err(io::Error::other("disk full"))
        });
        assert!(e.is_err());
        assert_eq!(fs::read_to_string(d.join("a")).unwrap(), "old a");
        assert!(!d.join("b").exists());
        assert!(!kept(d, "a").exists());
    }
}
