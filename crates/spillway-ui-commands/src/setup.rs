//! Adding an environment, linking GitHub and creating a project: the functions of the `spillway`
//! library that the command line runs, with their answers for the view. No answer holds a token
//! or a device code.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use spillway::client::{self, Environment};
use spillway::deploy::{self, Report, Repositories};
use spillway::enroll;
use spillway::failure::{failed, Failure};
use spillway::github::{self, DeviceFlow};
use spillway::github_app;
use spillway::transport::Program;
use spillway_common::envelope::{Event, VersionInfo};
use spillway_common::repository::PreparedKey;
use spillway_common::request::Actor;
use spillway_routing::plain;

use crate::app::{lock, App};
use crate::{CommandError, Fleet};

#[derive(Serialize)]
pub(crate) struct GithubApp {
    client_id: Option<String>,
    /// The client id comes from the environment variable, which wins over the saved one.
    from_variable: bool,
}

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

/// An account the app is installed on.
#[derive(Serialize)]
pub(crate) struct Access {
    account: String,
    repositories: usize,
    /// Every repository of the account, the next ones included.
    all: bool,
    suspended: bool,
    /// Permissions, in the words of GitHub's API.
    missing: Vec<&'static str>,
    /// `false`: GitHub does not say that the app may create repositories.
    creates: bool,
}

/// The pages of GitHub the view may ask for.
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum GithubPage {
    NewApp,
    Device,
    Apps,
    Permissions,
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

/// A deployment that is ready for its next step.
#[derive(Serialize)]
pub(crate) struct Ready {
    repository: String,
    environment: String,
    next: &'static str,
    notes: Vec<String>,
}

impl Ready {
    fn new(deployment: deploy::Deployment, notes: Notes) -> Self {
        Self {
            repository: deployment.repository,
            environment: deployment.env,
            next: deployment.next.as_str(),
            notes: notes.0,
        }
    }
}

/// What one step left.
#[derive(Serialize)]
pub(crate) struct Stepped {
    repository: String,
    environment: String,
    next: &'static str,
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

    /// The operator's GitHub App.
    pub(crate) fn github_app(&self) -> Result<GithubApp, CommandError> {
        let app = github_app::chosen(&self.config)?;
        Ok(GithubApp {
            from_variable: app.as_ref().is_some_and(|a| a.from_variable),
            client_id: app.map(|a| a.client_id),
        })
    }

    /// Saves a client id once GitHub knows it and accepts to link through it. The code GitHub
    /// gives for that is dropped.
    pub(crate) fn github_app_check(&self, client_id: &str) -> Result<GithubApp, CommandError> {
        github_app::check(client_id)?;
        DeviceFlow::start(client_id).map_err(Failure::from)?;
        github_app::save(&self.config, client_id)?;
        self.github_app()
    }

    /// One of the pages of GitHub the setup goes through, in the browser. The view gives no
    /// address.
    pub(crate) fn github_open(&self, page: GithubPage) -> Result<(), CommandError> {
        let address = match page {
            GithubPage::NewApp => {
                let since = SystemTime::now().duration_since(UNIX_EPOCH);
                github_app::new_app(since.map_or(0, |d| d.subsec_nanos()))
            }
            GithubPage::Device => github_app::DEVICE.into(),
            GithubPage::Apps => github_app::APPS.into(),
            GithubPage::Permissions => {
                let found = github::installations(&deploy::token()?).map_err(failed)?;
                let slug = found.into_iter().find_map(|i| i.slug);
                slug.map_or(github_app::APPS.into(), |slug| {
                    format!("{}/{slug}/permissions", github_app::APPS)
                })
            }
        };
        self.fleet
            .open_url(&address)
            .map_err(|why| CommandError::new("failed", why))
    }

    /// Where the app is installed, and what it lacks there.
    pub(crate) fn github_access(&self) -> Result<Vec<Access>, CommandError> {
        let token = deploy::token()?;
        github::installations(&token)
            .map_err(failed)?
            .into_iter()
            .map(|found| {
                let one = std::slice::from_ref(&found);
                let seen = github::repositories(&token, one).map_err(failed)?;
                Ok(Access {
                    repositories: seen.len(),
                    account: found.account,
                    all: found.all_repositories,
                    suspended: found.suspended,
                    missing: found.missing,
                    creates: found.creates,
                })
            })
            .collect()
    }

    pub(crate) fn github_link_start(&self) -> Result<Started, CommandError> {
        let app = github_app::chosen(&self.config)?
            .ok_or_else(|| CommandError::new("no_github_app", "no GitHub App is set"))?;
        // Before showing a code: the token must have somewhere to go.
        github::is_linked().map_err(failed)?;
        let flow = DeviceFlow::start(&app.client_id).map_err(Failure::from)?;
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
            return Err(Failure::from(github::code_expired()).into());
        }
        if Instant::now() < next {
            *held = Some((flow, next));
            return Ok(Linked { login: None });
        }
        // From here, an error ends the flow.
        let Some(session) = flow.poll().map_err(Failure::from)? else {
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
    ) -> Result<Ready, CommandError> {
        let environment = self.listed(environment)?;
        let _running = Deploying::start(&self.ongoing.deploying, name)?;
        let mut notes = Notes::default();
        let owner = owner.filter(|o| !o.is_empty());
        let full = deploy::create(&environment, owner, name, !public, &mut notes)?;
        let deployment = deploy::begin(&environment.name, &full)?;
        Ok(Ready::new(deployment, notes))
    }

    /// Records the deployment of an existing repository, or finds the one that stopped.
    pub(crate) fn project_deploy(
        &self,
        environment: &str,
        repository: &str,
    ) -> Result<Ready, CommandError> {
        let environment = self.listed(environment)?;
        let _running = self.running(repository)?;
        // Nothing is recorded for an environment that cannot take it.
        self.fleet.version(&environment.name, Program::Env)?;
        let deployment = deploy::begin(&environment.name, repository)?;
        Ok(Ready::new(deployment, Notes::default()))
    }

    /// Runs the next step of a deployment, and that one only.
    pub(crate) fn project_step(
        &self,
        environment: &str,
        repository: &str,
    ) -> Result<Stepped, CommandError> {
        let environment = self.listed(environment)?;
        let _running = self.running(repository)?;
        let mut notes = Notes::default();
        let done = deploy::step(&environment, repository, &Actor::Operator, &mut notes);
        // Even a failure may have changed something.
        self.changed();
        let done = done?;
        Ok(Stepped {
            repository: repository.into(),
            environment: environment.name.clone(),
            next: done.next.as_str(),
            key: done.key.map(|key| Key {
                title: plain(&key.key_title),
                public_key: plain(&key.public_key),
                fingerprint: plain(&key.fingerprint),
                old_fingerprint: key.old_fingerprint.map(|f| plain(&f)),
            }),
            url: done.workspace.and_then(|w| w.url).map(|u| plain(&u)),
            notes: notes.0,
        })
    }

    /// The environment need not be listed any more, nor answer.
    pub(crate) fn project_abandon(
        &self,
        environment: &str,
        repository: &str,
    ) -> Result<(), CommandError> {
        let _running = self.running(repository)?;
        if !deploy::abandon(environment, repository)? {
            return Err(invalid("no such deployment"));
        }
        Ok(())
    }

    fn running(&self, repository: &str) -> Result<Deploying<'_>, CommandError> {
        let full = deploy::full_name(repository)?;
        let name = full.rsplit('/').next().unwrap_or(full);
        Deploying::start(&self.ongoing.deploying, name)
    }

    /// Erases the tokens here. A link waiting for its code is dropped, so that it cannot store
    /// a new one afterwards.
    pub(crate) fn github_unlink(&self) -> Result<(), CommandError> {
        let mut pending = lock(&self.ongoing.link);
        *pending = None;
        let _lock = github::lock(&deploy::state_folder()?).map_err(failed)?;
        github::forget().map_err(failed)?;
        Ok(())
    }

    pub(crate) fn github_repositories(&self, page: u32) -> Result<Repositories, CommandError> {
        Ok(deploy::repositories(page)?)
    }
}
