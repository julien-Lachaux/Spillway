//! Adding an environment, linking GitHub and creating a project: the functions of the `spillway`
//! library that the command line runs, with their answers for the view. No answer holds a token
//! or a device code.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use spillway::client::{self, Environment};
use spillway::deploy::{self, Outcome, Report};
use spillway::enroll;
use spillway::failure::{failed, Failure};
use spillway::github::{self, DeviceFlow};
use spillway_common::envelope::{Event, VersionInfo};
use spillway_common::repository::PreparedKey;
use spillway_common::request::Actor;
use spillway_routing::plain;

use crate::app::{lock, App};
use crate::{CommandError, Fleet};

/// What the application holds between two commands.
#[derive(Default)]
pub(crate) struct Ongoing {
    /// The link waiting for its code, and when GitHub may be asked again. In memory only.
    link: Mutex<Option<(DeviceFlow, Instant)>>,
    /// The names of the repositories being deployed.
    deploying: Mutex<BTreeSet<String>>,
}

#[derive(Serialize)]
pub(crate) struct Offered {
    name: String,
    address: String,
    fingerprint: String,
    version: String,
    /// Why every action would be refused.
    blocked: Option<String>,
}

impl Offered {
    fn new(name: &str, address: &str, fingerprint: String, version: VersionInfo) -> Self {
        Self {
            name: name.into(),
            address: address.into(),
            fingerprint,
            blocked: client::compatible(&version).err().map(|p| plain(&p.text())),
            version: plain(&version.version),
        }
    }
}

#[derive(Serialize)]
pub(crate) struct Linked {
    login: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct Started {
    code: String,
    page: String,
    interval: u64,
}

#[derive(Serialize)]
pub(crate) struct Deployment {
    repository: String,
    environment: String,
    next: &'static str,
}

#[derive(Serialize)]
struct Key {
    title: String,
    public_key: String,
    fingerprint: String,
    old_fingerprint: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct Done {
    repository: String,
    environment: String,
    state: &'static str,
    key: Option<Key>,
    url: Option<String>,
    notes: Vec<String>,
}

/// Keeps what the client says; the key is shown by the view, which then runs the step again.
#[derive(Default)]
struct Notes(Vec<String>);

impl Report for Notes {
    fn note(&mut self, message: &str) {
        self.0.push(plain(message));
    }

    fn progress(&mut self, _: Event) {}

    fn key_added(&mut self, _: &str, _: &PreparedKey) -> bool {
        false
    }
}

impl From<Failure> for CommandError {
    fn from(failure: Failure) -> Self {
        Self::new(&failure.code, failure.message)
    }
}

fn invalid(message: impl AsRef<str>) -> CommandError {
    CommandError::new("invalid_request", message)
}

/// Held while a repository is deployed: two runs would share its temporary clone.
struct Deploying<'a>(&'a Mutex<BTreeSet<String>>, String);

impl<'a> Deploying<'a> {
    fn start(all: &'a Mutex<BTreeSet<String>>, name: &str) -> Result<Self, CommandError> {
        let name = name.to_ascii_lowercase();
        if !lock(all).insert(name.clone()) {
            return Err(CommandError::new(
                "already_running",
                "this repository is already being deployed",
            ));
        }
        Ok(Self(all, name))
    }
}

impl Drop for Deploying<'_> {
    fn drop(&mut self) {
        lock(self.0).remove(&self.1);
    }
}

impl<F: Fleet> App<F> {
    /// The test of the connection: nothing is kept.
    pub(crate) fn environment_probe(
        &self,
        name: &str,
        address: &str,
    ) -> Result<Offered, CommandError> {
        let found = enroll::probe(&self.config, name, address)?;
        Ok(Offered::new(
            name,
            address,
            found.fingerprint,
            found.version,
        ))
    }

    /// Pins the key whose fingerprint the operator confirmed, and no other.
    pub(crate) fn environment_add(
        &self,
        name: &str,
        address: &str,
        fingerprint: &str,
    ) -> Result<Offered, CommandError> {
        let (named, version) = enroll::add(&self.config, name, address, |found| {
            if found == fingerprint {
                return Ok(());
            }
            Err(Failure {
                code: "fingerprint_changed".into(),
                ..failed(format!(
                    "the machine now presents {found}, which is not the confirmed key: \
                     nothing was added"
                ))
            })
        })?;
        self.changed();
        Ok(Offered::new(name, address, named.fingerprint, version))
    }

    pub(crate) fn github_status(&self) -> Result<Linked, CommandError> {
        if !github::is_linked().map_err(failed)? {
            return Ok(Linked { login: None });
        }
        let login = github::login(&deploy::token()?).map_err(failed)?;
        Ok(Linked { login: Some(login) })
    }

    pub(crate) fn github_link_start(
        &self,
        client_id: Option<&str>,
    ) -> Result<Started, CommandError> {
        let client_id = deploy::client_id(
            client_id.filter(|id| !id.is_empty()),
            std::env::var(deploy::CLIENT_ID).ok(),
            deploy::APP_CLIENT_ID,
        )
        .ok_or_else(|| invalid("give the client id of your GitHub App (device flow enabled)"))?;
        // Before showing a code: the token must have somewhere to go.
        github::is_linked().map_err(failed)?;
        let flow = DeviceFlow::start(&client_id).map_err(failed)?;
        let started = Started {
            code: flow.code.clone(),
            page: flow.page.clone(),
            interval: flow.interval,
        };
        let next = Instant::now() + Duration::from_secs(flow.interval);
        *lock(&self.ongoing.link) = Some((flow, next));
        Ok(started)
    }

    /// GitHub is asked no more often than it allows, however often the view asks.
    pub(crate) fn github_link_poll(&self) -> Result<Linked, CommandError> {
        let mut held = lock(&self.ongoing.link);
        let (mut flow, next) = held
            .take()
            .ok_or_else(|| CommandError::new("no_link_pending", "no link was started"))?;
        if flow.expired() {
            return Err(failed(github::code_expired()).into());
        }
        if Instant::now() < next {
            *held = Some((flow, next));
            return Ok(Linked { login: None });
        }
        // From here, an error ends the flow.
        let Some(session) = flow.poll().map_err(failed)? else {
            let next = Instant::now() + Duration::from_secs(flow.interval);
            *held = Some((flow, next));
            return Ok(Linked { login: None });
        };
        let login = github::login(&session.access).map_err(failed)?;
        let _lock = github::lock(&deploy::state_folder()?).map_err(failed)?;
        github::store(&session).map_err(failed)?;
        Ok(Linked { login: Some(login) })
    }

    pub(crate) fn deployments(&self) -> Result<Vec<Deployment>, CommandError> {
        let all = deploy::deployments()?.into_values();
        Ok(all
            .map(|d| Deployment {
                repository: plain(&d.repository),
                environment: plain(&d.env),
                next: d.next.as_str(),
            })
            .collect())
    }

    fn listed(&self, name: &str) -> Result<Environment, CommandError> {
        Environment::listed(&self.config, name)
            .map_err(|e| CommandError::new("local_data", e))?
            .ok_or_else(|| invalid(format!("no environment is named '{name}'")))
    }

    pub(crate) fn project_create(
        &self,
        environment: &str,
        name: &str,
        owner: Option<&str>,
        public: bool,
    ) -> Result<Done, CommandError> {
        let environment = self.listed(environment)?;
        let _running = Deploying::start(&self.ongoing.deploying, name)?;
        let mut notes = Notes::default();
        let owner = owner.filter(|o| !o.is_empty());
        let full = deploy::create(&environment, owner, name, !public, &mut notes)?;
        self.run_deploy(&environment, full, notes)
    }

    pub(crate) fn project_deploy(
        &self,
        environment: &str,
        repository: &str,
    ) -> Result<Done, CommandError> {
        let environment = self.listed(environment)?;
        let full = deploy::full_name(repository)?.to_string();
        let name = full.rsplit('/').next().unwrap_or(&full);
        let _running = Deploying::start(&self.ongoing.deploying, name)?;
        self.run_deploy(&environment, full.clone(), Notes::default())
    }

    fn run_deploy(
        &self,
        environment: &Environment,
        repository: String,
        mut notes: Notes,
    ) -> Result<Done, CommandError> {
        let actor = Actor::Operator;
        let done = deploy::deploy(environment, &repository, None, None, &actor, &mut notes);
        // Even a failure may have changed something.
        self.changed();
        let (state, key, url) = match done? {
            Outcome::Done(workspace) => ("done", None, workspace.url.map(|u| plain(&u))),
            Outcome::Key(key) => {
                let key = Key {
                    title: plain(&key.key_title),
                    public_key: plain(&key.public_key),
                    fingerprint: plain(&key.fingerprint),
                    old_fingerprint: key.old_fingerprint.map(|f| plain(&f)),
                };
                ("key", Some(key), None)
            }
        };
        Ok(Done {
            repository,
            environment: environment.name.clone(),
            state,
            key,
            url,
            notes: notes.0,
        })
    }
}
