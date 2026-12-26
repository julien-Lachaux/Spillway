//! The SQLite database of the workstation.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::{migrations, name, Error, Event, Fact, Onsets};

const MAX_BODY_BYTES: usize = 1024 * 1024;
/// Recorded events are forgotten past this age, and past this number.
const EVENT_DAYS: i64 = 90;
const MAX_EVENTS: i64 = 5000;

/// What is remembered of an environment. The bodies are the types of the contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Info,
    Stats,
    Workspaces,
    Repositories,
    Groups,
    Checks,
    Runs,
    Worktrees,
    /// The clones whose deploy key GitHub refused when it was last checked.
    RevokedKeys,
    /// What the next reading is compared with ([`crate::observe`]).
    Seen,
    SeenOrchestrator,
    /// The notifications the watcher already saw ([`crate::alerts`]).
    Told,
    /// What the operator approved from this workstation, to say what changed since.
    Approved,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Stats => "stats",
            Self::Workspaces => "workspaces",
            Self::Repositories => "repositories",
            Self::Groups => "groups",
            Self::Checks => "checks",
            Self::Runs => "runs",
            Self::Worktrees => "worktrees",
            Self::RevokedKeys => "revoked-keys",
            Self::Seen => "seen",
            Self::SeenOrchestrator => "seen-orchestrator",
            Self::Told => "told",
            Self::Approved => "approved",
        }
    }
}

/// A remembered answer and when the workstation received it (seconds since the epoch).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved<T> {
    pub observed_at: i64,
    pub value: T,
}

/// Where the database is, from the environment variables of the client.
pub fn default_path(var: &dyn Fn(&str) -> Option<OsString>) -> Result<PathBuf, Error> {
    let absolute = |name: &str| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let (base, needed) = if cfg!(windows) {
        (absolute("LOCALAPPDATA"), "LOCALAPPDATA")
    } else {
        (
            absolute("XDG_STATE_HOME")
                .or_else(|| absolute("HOME").map(|home| home.join(".local/state"))),
            "HOME",
        )
    };
    base.map(|base| base.join("spillway").join("client").join("ui.sqlite"))
        .ok_or_else(|| Error::File(format!("cannot find the state folder: set {needed}")))
}

pub struct Store {
    pub(crate) connection: Connection,
}

impl Store {
    /// Open the database, creating or migrating it as needed.
    pub fn open(path: &Path) -> Result<Self, Error> {
        prepare(path)?;
        let mut connection = Connection::open(path)?;
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.pragma_update(None, "trusted_schema", false)?;
        migrations::apply(&mut connection)?;
        Ok(Self { connection })
    }

    /// Replace what was known of `kind` for this environment.
    pub fn save_state<T: Serialize>(
        &self,
        environment: &str,
        kind: Kind,
        observed_at: i64,
        value: &T,
    ) -> Result<(), Error> {
        let environment = name::environment(environment)?;
        let body = serde_json::to_string(value)
            .map_err(|e| Error::Invalid(format!("cannot encode the state: {e}")))?;
        if body.len() > MAX_BODY_BYTES {
            return Err(Error::Invalid("the state is too large to be kept".into()));
        }
        self.connection.execute(
            "INSERT OR REPLACE INTO last_state (environment, kind, observed_at, body)
             VALUES (?1, ?2, ?3, ?4)",
            params![environment, kind.as_str(), observed_at, body],
        )?;
        Ok(())
    }

    /// The last known `kind` of an environment. A body of an older shape counts as absent.
    pub fn state<T: DeserializeOwned>(
        &self,
        environment: &str,
        kind: Kind,
    ) -> Result<Option<Saved<T>>, Error> {
        let row: Option<(i64, String)> = self
            .connection
            .query_row(
                "SELECT observed_at, body FROM last_state WHERE environment = ?1 AND kind = ?2",
                params![name::environment(environment)?, kind.as_str()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        Ok(row.and_then(|(observed_at, body)| {
            let value = serde_json::from_str(&body).ok()?;
            Some(Saved { observed_at, value })
        }))
    }

    /// Record what happened and what the next reading is compared with: both, or neither.
    pub fn record<T: Serialize>(
        &mut self,
        environment: &str,
        kind: Kind,
        seen: &T,
        events: &[Event],
        now: i64,
    ) -> Result<(), Error> {
        // Rolled back when dropped before the commit.
        let transaction = self.connection.unchecked_transaction()?;
        self.save_state(environment, kind, now, seen)?;
        self.insert(events, now)?;
        transaction.commit()?;
        Ok(())
    }

    /// Record events on their own.
    pub fn add_events(&mut self, events: &[Event], now: i64) -> Result<(), Error> {
        let transaction = self.connection.unchecked_transaction()?;
        self.insert(events, now)?;
        transaction.commit()?;
        Ok(())
    }

    fn insert(&self, events: &[Event], now: i64) -> Result<(), Error> {
        if events.is_empty() {
            return Ok(());
        }
        for event in events {
            let fact = serde_json::to_string(&event.fact)
                .map_err(|e| Error::Invalid(format!("cannot encode the event: {e}")))?;
            self.connection.execute(
                "INSERT INTO event (at, recorded_at, environment, fact) VALUES (?1, ?2, ?3, ?4)",
                params![event.at, now, name::environment(&event.environment)?, fact],
            )?;
        }
        self.connection.execute(
            "DELETE FROM event WHERE recorded_at < ?1
             OR id <= (SELECT max(id) FROM event) - ?2",
            params![now.saturating_sub(EVENT_DAYS * 86_400), MAX_EVENTS],
        )?;
        Ok(())
    }

    /// Keep what GitHub said of the settings of a repository (`owner/repo`).
    pub fn save_github<T: Serialize>(
        &self,
        repository: &str,
        observed_at: i64,
        value: &T,
    ) -> Result<(), Error> {
        let body = serde_json::to_string(value)
            .map_err(|e| Error::Invalid(format!("cannot encode the settings: {e}")))?;
        if body.len() > MAX_BODY_BYTES {
            return Err(Error::Invalid(
                "the settings are too large to be kept".into(),
            ));
        }
        self.connection.execute(
            "INSERT OR REPLACE INTO github_settings (repository, observed_at, body)
             VALUES (?1, ?2, ?3)",
            params![name::repository(repository)?, observed_at, body],
        )?;
        Ok(())
    }

    /// The last settings read, by repository. A body of an older shape counts as absent.
    pub fn github<T: DeserializeOwned>(&self) -> Result<BTreeMap<String, Saved<T>>, Error> {
        let mut statement = self
            .connection
            .prepare("SELECT repository, observed_at, body FROM github_settings")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
        let mut all = BTreeMap::new();
        for row in rows {
            let (repository, observed_at, body): (String, i64, String) = row?;
            if let Ok(value) = serde_json::from_str(&body) {
                all.insert(repository, Saved { observed_at, value });
            }
        }
        Ok(all)
    }

    /// The recorded events, the last recorded first. One of a newer version is left out.
    pub fn events(&self) -> Result<Vec<Event>, Error> {
        let mut statement = self
            .connection
            .prepare("SELECT at, environment, fact FROM event ORDER BY id DESC")?;
        let rows = statement.query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get::<_, String>(2)?))
        })?;
        let mut events = Vec::new();
        for row in rows {
            let (at, environment, fact) = row?;
            if let Ok(fact) = serde_json::from_str::<Fact>(&fact) {
                events.push(Event {
                    at,
                    environment,
                    fact,
                });
            }
        }
        Ok(events)
    }

    /// Whether anything is remembered of an environment.
    pub fn has_state(&self, environment: &str) -> Result<bool, Error> {
        Ok(self.connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM last_state WHERE environment = ?1)",
            [name::environment(environment)?],
            |row| row.get(0),
        )?)
    }

    /// When each condition that still holds was first seen (see [`crate::attention`]).
    pub fn onsets(&self) -> Result<Onsets, Error> {
        let mut statement = self
            .connection
            .prepare("SELECT key, since FROM open_issue")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Replace them: what is not there has ended.
    pub fn save_onsets(&mut self, onsets: &Onsets) -> Result<(), Error> {
        let transaction = self.connection.transaction()?;
        transaction.execute("DELETE FROM open_issue", [])?;
        for (key, since) in onsets {
            transaction.execute(
                "INSERT INTO open_issue (key, since) VALUES (?1, ?2)",
                params![key, since],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Mark notifications as read. The first date of a mark is kept.
    pub fn mark_read(&mut self, ids: &[&str], now: i64) -> Result<(), Error> {
        let transaction = self.connection.transaction()?;
        for id in ids {
            transaction.execute(
                "INSERT OR IGNORE INTO read_notification (id, read_at) VALUES (?1, ?2)",
                params![name::notification(id)?, now],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Take the marks off.
    pub fn mark_unread(&mut self, ids: &[&str]) -> Result<(), Error> {
        let transaction = self.connection.transaction()?;
        for id in ids {
            transaction.execute(
                "DELETE FROM read_notification WHERE id = ?1",
                [name::notification(id)?],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn is_read(&self, id: &str) -> Result<bool, Error> {
        Ok(self.connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM read_notification WHERE id = ?1)",
            [name::notification(id)?],
            |row| row.get(0),
        )?)
    }
}

/// A file of this account only, created before SQLite opens it: its journal takes its mode.
fn prepare(path: &Path) -> Result<(), Error> {
    let shown = path.display().to_string().escape_default().to_string();
    let cannot = |e: std::io::Error| Error::File(format!("cannot use {shown}: {e}"));
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| Error::File("the database needs a folder".into()))?;
    let mut folder = fs::DirBuilder::new();
    folder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
    folder.create(parent).map_err(cannot)?;

    let mut file = fs::OpenOptions::new();
    file.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut file, 0o600);
    match file.open(path) {
        Ok(_) => return Ok(()),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
        Err(e) => return Err(cannot(e)),
    }
    let meta = fs::symlink_metadata(path).map_err(cannot)?;
    if !meta.is_file() {
        return Err(Error::File(format!("{shown} is not a regular file")));
    }
    #[cfg(unix)]
    if std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o077 != 0 {
        return Err(Error::File(format!(
            "{shown} is open to other accounts: run 'chmod 600' on it"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use spillway_common::environment::EnvironmentStats;

    use super::*;

    fn stats(cpu_percent: f64) -> EnvironmentStats {
        EnvironmentStats {
            cpu_percent,
            cpus: 4,
            mem_used_bytes: 1,
            mem_total_bytes: 2,
            sampled_at: "2026-12-22T00:00:00Z".into(),
        }
    }

    #[test]
    fn state_and_marks_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("client/ui.sqlite");
        let mut store = Store::open(&path).unwrap();
        store
            .save_state("dev-1", Kind::Stats, 10, &stats(1.0))
            .unwrap();
        store
            .save_state("dev-1", Kind::Stats, 20, &stats(2.0))
            .unwrap();
        store.mark_read(&["a", "b"], 30).unwrap();
        store.mark_read(&["a"], 40).unwrap();
        drop(store);

        let store = Store::open(&path).unwrap();
        let saved = store.state("dev-1", Kind::Stats).unwrap().unwrap();
        assert_eq!((saved.observed_at, saved.value), (20, stats(2.0)));
        assert_eq!(
            store
                .state::<EnvironmentStats>("dev-2", Kind::Stats)
                .unwrap(),
            None
        );
        assert!(store.is_read("a").unwrap());
        assert!(!store.is_read("c").unwrap());

        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);
    }

    #[test]
    fn a_body_of_another_shape_is_absent() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("ui.sqlite")).unwrap();
        store.save_state("local", Kind::Stats, 1, &"old").unwrap();
        assert_eq!(
            store
                .state::<EnvironmentStats>("local", Kind::Stats)
                .unwrap(),
            None
        );
    }

    #[test]
    fn wrong_names_ids_and_sizes_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("ui.sqlite")).unwrap();
        for bad in ["", "-a", "A", "a/b"] {
            assert!(store.save_state(bad, Kind::Info, 1, &1).is_err(), "{bad:?}");
        }
        let huge = "x".repeat(MAX_BODY_BYTES);
        assert!(store.save_state("a", Kind::Info, 1, &huge).is_err());
        for bad in ["", "a\nb", &"a".repeat(201)] {
            assert!(store.mark_read(&["ok", bad], 1).is_err(), "{bad:?}");
        }
        // All or nothing.
        assert!(!store.is_read("ok").unwrap());
    }

    #[test]
    fn open_files_links_and_damaged_files_are_refused_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ui.sqlite");
        drop(Store::open(&path).unwrap());

        let link = dir.path().join("link.sqlite");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(matches!(Store::open(&link), Err(Error::File(_))));

        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        assert!(matches!(Store::open(&path), Err(Error::File(_))));

        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let junk = b"not a database, however long it is".repeat(20);
        fs::write(&path, &junk).unwrap();
        assert!(matches!(Store::open(&path), Err(Error::Database(_))));
        assert_eq!(fs::read(&path).unwrap(), junk);
    }

    #[cfg(windows)]
    #[test]
    fn localappdata_is_used_on_windows() {
        let vars = |name: &str| (name == "LOCALAPPDATA").then(|| "C:\\a".into());
        assert_eq!(
            default_path(&vars).unwrap(),
            Path::new("C:\\a\\spillway\\client\\ui.sqlite")
        );
        assert!(default_path(&|_| None).is_err());
    }

    #[cfg(not(windows))]
    #[test]
    fn the_path_follows_the_state_folder() {
        let path = |vars: &[(&str, &str)]| {
            default_path(&|name| vars.iter().find(|(k, _)| *k == name).map(|(_, v)| v.into()))
        };
        assert_eq!(
            path(&[("XDG_STATE_HOME", "/s"), ("HOME", "/h")]).unwrap(),
            Path::new("/s/spillway/client/ui.sqlite")
        );
        assert_eq!(
            path(&[("XDG_STATE_HOME", "rel"), ("HOME", "/h")]).unwrap(),
            Path::new("/h/.local/state/spillway/client/ui.sqlite")
        );
        assert!(path(&[]).is_err());
    }

    #[test]
    fn the_settings_of_a_repository_are_replaced_and_another_shape_is_absent() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("ui.sqlite")).unwrap();
        store.save_github("octo/demo", 1, &1).unwrap();
        store.save_github("octo/demo", 2, &2).unwrap();
        store.save_github("octo/other", 3, &"text").unwrap();
        let all = store.github::<u32>().unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(
            (all["octo/demo"].observed_at, all["octo/demo"].value),
            (2, 2)
        );
        for bad in ["", "octo", "a/b/c", "a b/c", "octo/\n"] {
            assert!(store.save_github(bad, 1, &1).is_err(), "{bad:?}");
        }
    }
}
