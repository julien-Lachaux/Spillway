//! The schema, one SQL step per version. A released step is never edited: add one.

use rusqlite::{Connection, TransactionBehavior};

use crate::Error;

/// Marks the file as ours (`PRAGMA application_id`): "SPUI".
const APPLICATION_ID: i64 = 0x5350_5549;

const STEPS: &[&str] = &[
    "
    CREATE TABLE last_state (
        environment TEXT NOT NULL,
        kind        TEXT NOT NULL,
        observed_at INTEGER NOT NULL,
        body        TEXT NOT NULL,
        PRIMARY KEY (environment, kind)
    ) STRICT;
    CREATE TABLE read_notification (
        id      TEXT NOT NULL PRIMARY KEY,
        read_at INTEGER NOT NULL
    ) STRICT;
",
    "
    CREATE TABLE open_issue (
        key   TEXT NOT NULL PRIMARY KEY,
        since TEXT NOT NULL
    ) STRICT;
",
    "
    CREATE TABLE event (
        id          INTEGER PRIMARY KEY,
        at          TEXT NOT NULL,
        recorded_at INTEGER NOT NULL,
        environment TEXT NOT NULL,
        fact        TEXT NOT NULL
    ) STRICT;
",
    "
    CREATE TABLE github_settings (
        repository  TEXT NOT NULL PRIMARY KEY,
        observed_at INTEGER NOT NULL,
        body        TEXT NOT NULL
    ) STRICT;
",
];

pub fn apply(connection: &mut Connection) -> Result<(), Error> {
    apply_steps(connection, STEPS)
}

fn number(connection: &Connection, sql: &str) -> Result<i64, Error> {
    Ok(connection.query_row(sql, [], |row| row.get(0))?)
}

/// All the missing steps, or none.
fn apply_steps(connection: &mut Connection, steps: &[&str]) -> Result<(), Error> {
    // Immediate: a second process waits here, then finds the work done.
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let application = number(&transaction, "PRAGMA application_id")?;
    let version = number(&transaction, "PRAGMA user_version")?;
    let tables = number(&transaction, "SELECT count(*) FROM sqlite_schema")?;
    let new = application == 0 && version == 0 && tables == 0;
    if !new && application != APPLICATION_ID {
        return Err(Error::Foreign(
            "this database is not one of the Spillway interface".into(),
        ));
    }
    let done = usize::try_from(version)
        .ok()
        .filter(|done| *done <= steps.len())
        .ok_or_else(|| {
            Error::Foreign("this database was written by a newer Spillway: update it".into())
        })?;
    if done == steps.len() {
        return Ok(());
    }
    for step in &steps[done..] {
        transaction.execute_batch(step)?;
    }
    transaction.pragma_update(None, "application_id", APPLICATION_ID)?;
    transaction.pragma_update(None, "user_version", steps.len() as i64)?;
    transaction.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(connection: &Connection) -> i64 {
        number(connection, "PRAGMA user_version").unwrap()
    }

    #[test]
    fn a_new_database_gets_every_step_once() {
        let mut db = Connection::open_in_memory().unwrap();
        apply(&mut db).unwrap();
        apply(&mut db).unwrap();
        assert_eq!(version(&db), STEPS.len() as i64);
    }

    #[test]
    fn an_older_database_keeps_its_rows() {
        let mut db = Connection::open_in_memory().unwrap();
        apply_steps(&mut db, STEPS).unwrap();
        db.execute("INSERT INTO read_notification VALUES ('a', 1)", [])
            .unwrap();
        let mut next = STEPS.to_vec();
        next.push("ALTER TABLE read_notification ADD extra TEXT");
        apply_steps(&mut db, &next).unwrap();
        assert_eq!(version(&db), next.len() as i64);
        assert_eq!(
            number(&db, "SELECT count(*) FROM read_notification").unwrap(),
            1
        );
    }

    #[test]
    fn a_failed_step_changes_nothing() {
        let mut db = Connection::open_in_memory().unwrap();
        let steps = [STEPS[0], "CREATE TABLE more (x); nonsense"];
        assert!(apply_steps(&mut db, &steps).is_err());
        assert_eq!(version(&db), 0);
        assert_eq!(
            number(&db, "SELECT count(*) FROM sqlite_schema").unwrap(),
            0
        );
    }

    #[test]
    fn newer_and_foreign_databases_are_refused() {
        let mut db = Connection::open_in_memory().unwrap();
        apply(&mut db).unwrap();
        db.pragma_update(None, "user_version", 99).unwrap();
        assert!(matches!(apply(&mut db), Err(Error::Foreign(_))));

        let mut other = Connection::open_in_memory().unwrap();
        other.execute_batch("CREATE TABLE theirs (x)").unwrap();
        assert!(matches!(apply(&mut other), Err(Error::Foreign(_))));
        assert_eq!(version(&other), 0);
    }
}
