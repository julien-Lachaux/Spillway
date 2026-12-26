//! A list that can be old: the current answer of an environment, or what it said last
//! (`specs/spec-ui-data.md`, decision of 2026-12-22 about the last known state).

use jiff::Timestamp;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{Error, Kind, Store};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reading<T> {
    pub items: Vec<T>,
    /// `None` for a current answer; else when the workstation read it (UTC, RFC 3339).
    pub observed_at: Option<String>,
}

/// What to show of `kind`: `answer` when the environment gave one, which is then remembered,
/// else the last one. `None`: nothing was ever read, so it is unknown.
pub fn reading<T: Serialize + DeserializeOwned>(
    store: &Store,
    environment: &str,
    kind: Kind,
    answer: Option<Vec<T>>,
    now: i64,
) -> Result<Option<Reading<T>>, Error> {
    if let Some(items) = answer {
        match store.save_state(environment, kind, now, &items) {
            // Too large to be kept: it is still the current answer.
            Ok(()) | Err(Error::Invalid(_)) => {}
            Err(other) => return Err(other),
        }
        return Ok(Some(Reading {
            items,
            observed_at: None,
        }));
    }
    let Some(saved) = store.state::<Vec<T>>(environment, kind)? else {
        return Ok(None);
    };
    let at = Timestamp::from_second(saved.observed_at)
        .map_err(|_| Error::Invalid("refused reading time".into()))?;
    Ok(Some(Reading {
        items: saved.value,
        observed_at: Some(at.to_string()),
    }))
}
