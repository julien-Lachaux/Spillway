//! Every environment as the view shows it: what it says now, else what it said last.

use std::collections::BTreeMap;
use std::thread;

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{Map, Value};
use spillway::client::Problem;
use spillway::transport::Program;
use spillway_common::environment::{Check, EnvironmentInfo, EnvironmentStats};
use spillway_common::repository::Repository;
use spillway_common::workspace::Workspace;
use spillway_routing::plain;
use spillway_ui_data::{observe, Kind, Seen, Snapshot, Status, Store};

use crate::app::{lock, now, App};
use crate::approvals;
use crate::{CommandError, Fleet, Member};

const UNCONFIRMED: &str = "no host key confirmed: add it with 'spillway env add'";

fn empty(member: &Member, status: Status, reason: Option<String>) -> Snapshot {
    Snapshot {
        name: member.name.clone(),
        address: member.address.clone(),
        fingerprint: member.fingerprint.clone(),
        status,
        reason,
        version: None,
        last_contact: None,
        info: None,
        stats: None,
        checks: None,
        repositories: None,
        revoked_keys: Vec::new(),
        workspaces: None,
        approvals: None,
    }
}

/// The answer of one read command; `key` names the list inside it.
pub(crate) fn ask<T: DeserializeOwned>(
    fleet: &impl Fleet,
    environment: &str,
    command: &str,
    args: Map<String, Value>,
    key: Option<&str>,
) -> Result<T, Problem> {
    let mut data = fleet.call(environment, Program::Env, command, args)?;
    if let Some(key) = key {
        // `get_mut`, not an index: indexing anything but an object for writing panics.
        data = data.get_mut(key).map(Value::take).unwrap_or_default();
    }
    spillway::client::typed(data)
}

fn status_of(problem: &Problem) -> Status {
    match problem {
        Problem::Unreachable(_) => Status::Stale,
        Problem::Incompatible(_) => Status::Incompatible,
        Problem::Refused(_) => Status::Error,
    }
}

/// What the environment says now. Only what it answered is filled.
fn read(fleet: &impl Fleet, member: &Member) -> Snapshot {
    let Some(name) = member.name.as_deref() else {
        return empty(member, Status::Unconfirmed, Some(UNCONFIRMED.into()));
    };
    let mut snapshot = empty(member, Status::Ok, None);
    let mut failed = None;
    match fleet.version(name, Program::Env) {
        Ok(version) => snapshot.version = Some(version.version),
        Err(problem) => failed = Some(problem),
    }
    if failed.is_none() {
        let none = Map::new;
        match ask::<EnvironmentInfo>(fleet, name, "environment.info", none(), None) {
            Ok(info) => snapshot.info = Some(info),
            Err(problem) => failed = Some(problem),
        }
        match ask::<Vec<Workspace>>(fleet, name, "workspace.list", none(), Some("workspaces")) {
            Ok(list) => snapshot.workspaces = Some(list),
            Err(problem) => failed = Some(problem),
        }
        // Unknown when not answered: they block nothing.
        snapshot.stats =
            ask::<EnvironmentStats>(fleet, name, "environment.stats", none(), None).ok();
        snapshot.checks =
            ask::<Vec<Check>>(fleet, name, "environment.check", none(), Some("checks")).ok();
        snapshot.repositories =
            ask::<Vec<Repository>>(fleet, name, "repo.list", none(), Some("repositories")).ok();
        snapshot.approvals = approvals::pending(fleet, name).ok();
    }
    if let Some(problem) = failed {
        snapshot.status = status_of(&problem);
        snapshot.reason = Some(plain(&problem.text()));
    }
    snapshot
}

/// Keep what was answered. A value too large to be kept is still the current answer.
fn keep<T: Serialize>(
    store: &Store,
    name: &str,
    kind: Kind,
    value: Option<&T>,
    at: i64,
) -> Result<(), CommandError> {
    let Some(value) = value else { return Ok(()) };
    match store.save_state(name, kind, at, value) {
        Ok(()) | Err(spillway_ui_data::Error::Invalid(_)) => Ok(()),
        Err(other) => Err(other.into()),
    }
}

/// Fill what was not answered with what was read last.
fn recall<T: DeserializeOwned>(
    store: &Store,
    name: &str,
    kind: Kind,
    value: &mut Option<T>,
    latest: &mut Option<i64>,
) -> Result<(), CommandError> {
    if value.is_none() {
        if let Some(saved) = store.state::<T>(name, kind)? {
            *latest = (*latest).max(Some(saved.observed_at));
            *value = Some(saved.value);
        }
    }
    Ok(())
}

/// Record what changed since the last reading.
fn record(
    store: &mut Store,
    snapshot: &Snapshot,
    known: bool,
    at: i64,
) -> Result<(), CommandError> {
    let (Some(name), Some(now)) = (snapshot.name.as_deref(), time(at)) else {
        return Ok(());
    };
    let before = store.state::<Seen>(name, Kind::Seen)?.map(|s| s.value);
    let client = env!("CARGO_PKG_VERSION");
    let (seen, events) = observe(before.as_ref(), known, snapshot, client, &now);
    if before.as_ref() == Some(&seen) && events.is_empty() {
        return Ok(());
    }
    match store.record(name, Kind::Seen, &seen, &events, at) {
        // Too much to be compared next time: nothing is recorded, the reading stays good.
        Ok(()) | Err(spillway_ui_data::Error::Invalid(_)) => Ok(()),
        Err(other) => Err(other.into()),
    }
}

fn settle(store: &Store, snapshot: &mut Snapshot, at: i64) -> Result<(), CommandError> {
    let Some(name) = snapshot.name.clone() else {
        return Ok(());
    };
    let name = name.as_str();
    keep(store, name, Kind::Info, snapshot.info.as_ref(), at)?;
    keep(store, name, Kind::Stats, snapshot.stats.as_ref(), at)?;
    keep(store, name, Kind::Checks, snapshot.checks.as_ref(), at)?;
    keep(
        store,
        name,
        Kind::Repositories,
        snapshot.repositories.as_ref(),
        at,
    )?;
    keep(
        store,
        name,
        Kind::Workspaces,
        snapshot.workspaces.as_ref(),
        at,
    )?;
    let answered = snapshot.info.is_some() || snapshot.workspaces.is_some();
    let mut latest = answered.then_some(at);
    // An environment that answers shows nothing old: what it did not say stays unknown.
    if snapshot.status != Status::Ok {
        recall(store, name, Kind::Info, &mut snapshot.info, &mut latest)?;
        recall(store, name, Kind::Stats, &mut snapshot.stats, &mut latest)?;
        recall(store, name, Kind::Checks, &mut snapshot.checks, &mut latest)?;
        recall(
            store,
            name,
            Kind::Repositories,
            &mut snapshot.repositories,
            &mut latest,
        )?;
        recall(
            store,
            name,
            Kind::Workspaces,
            &mut snapshot.workspaces,
            &mut latest,
        )?;
        if snapshot.version.is_none() {
            snapshot.version = snapshot.info.as_ref().map(|i| i.version.clone());
        }
    }
    snapshot.last_contact = latest.and_then(time);
    if snapshot.status == Status::Ok {
        let refused = revoked_keys(store, name)?;
        snapshot.revoked_keys = snapshot
            .repositories
            .iter()
            .flatten()
            // A new key has another fingerprint: what was said of the old one is over.
            .filter(|r| {
                refused.get(&r.project).map(String::as_str) == r.key.fingerprint.as_deref()
                    && r.key.fingerprint.is_some()
            })
            .map(|r| r.project.clone())
            .collect();
    }
    Ok(())
}

/// Project to the fingerprint of the key GitHub refused.
pub(crate) fn revoked_keys(
    store: &Store,
    name: &str,
) -> Result<BTreeMap<String, String>, CommandError> {
    let saved = store.state(name, Kind::RevokedKeys)?;
    Ok(saved.map(|s| s.value).unwrap_or_default())
}

pub(crate) fn time(seconds: i64) -> Option<String> {
    let at = jiff::Timestamp::from_second(seconds).ok()?;
    Some(at.to_string())
}

/// Read every environment at the same time; the order of the list is kept.
pub(crate) fn collect<F: Fleet>(app: &App<F>) -> Result<Vec<Snapshot>, CommandError> {
    let members = app
        .fleet
        .members()
        .map_err(|e| CommandError::new("local_data", e))?;
    let fleet = &app.fleet;
    let mut all: Vec<Snapshot> = thread::scope(|scope| {
        let calls: Vec<_> = members
            .iter()
            .map(|m| (m, scope.spawn(move || read(fleet, m))))
            .collect();
        calls
            .into_iter()
            .map(|(member, call)| {
                call.join()
                    .unwrap_or_else(|_| empty(member, Status::Stale, Some("internal error".into())))
            })
            .collect()
    });
    let at = now();
    let mut store = lock(&app.store);
    for snapshot in &mut all {
        // Before what this reading leaves: an earlier version kept no event.
        let known = match snapshot.name.as_deref() {
            Some(name) => store.has_state(name)?,
            None => false,
        };
        settle(&store, snapshot, at)?;
        record(&mut store, snapshot, known, at)?;
    }
    Ok(all)
}
