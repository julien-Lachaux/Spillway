//! What the database forgets. Run by the caller, never on its own.

use std::collections::HashSet;

use crate::{name, Error, Store};

/// Age after which the mark of a vanished notification is dropped.
pub const READ_MARK_DAYS: i64 = 90;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Purged {
    pub states: usize,
    pub read_marks: usize,
}

impl Store {
    /// Forget the state of the environments not in `known` (`local` is always kept), and the
    /// read marks older than [`READ_MARK_DAYS`] that are not in `live`, the notifications the
    /// caller computes now.
    pub fn purge(&mut self, known: &[&str], live: &[&str], now: i64) -> Result<Purged, Error> {
        let mut known: HashSet<&str> = known
            .iter()
            .map(|n| name::environment(n))
            .collect::<Result<_, _>>()?;
        known.insert("local");
        let live: HashSet<&str> = live.iter().copied().collect();
        let cutoff = now.saturating_sub(READ_MARK_DAYS * 86_400);

        let transaction = self.connection.transaction()?;
        let mut purged = Purged::default();
        let environments: Vec<String> = transaction
            .prepare("SELECT DISTINCT environment FROM last_state")?
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        for gone in environments.iter().filter(|e| !known.contains(e.as_str())) {
            purged.states +=
                transaction.execute("DELETE FROM last_state WHERE environment = ?1", [gone])?;
        }
        let old: Vec<String> = transaction
            .prepare("SELECT id FROM read_notification WHERE read_at < ?1")?
            .query_map([cutoff], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        for id in old.iter().filter(|id| !live.contains(id.as_str())) {
            purged.read_marks +=
                transaction.execute("DELETE FROM read_notification WHERE id = ?1", [id])?;
        }
        transaction.commit()?;
        Ok(purged)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kind;

    #[test]
    fn only_vanished_environments_and_old_vanished_marks_go() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("ui.sqlite")).unwrap();
        for environment in ["local", "kept", "gone"] {
            store.save_state(environment, Kind::Info, 1, &1).unwrap();
        }
        let now = 1000 * 86_400;
        let cutoff = now - READ_MARK_DAYS * 86_400;
        store.mark_read(&["old", "old-live"], cutoff - 1).unwrap();
        store.mark_read(&["recent"], cutoff).unwrap();

        let purged = store.purge(&["kept"], &["old-live"], now).unwrap();
        assert_eq!(
            purged,
            Purged {
                states: 1,
                read_marks: 1
            }
        );
        let has = |e| store.state::<i32>(e, Kind::Info).unwrap().is_some();
        assert!(has("local") && has("kept") && !has("gone"));
        assert!(!store.is_read("old").unwrap());
        assert!(store.is_read("old-live").unwrap() && store.is_read("recent").unwrap());
    }
}
