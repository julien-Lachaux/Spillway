//! Adding an environment, linking GitHub and creating a project: the functions of the `spillway`
//! library that the command line runs, with their answers for the view. No answer holds a token
//! or a device code.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use spillway::brief;
use spillway::checks::{self, Check, Passed, Wanted};
use spillway::client::{self, Environment};
use spillway::deploy::{self, Owner, Report, Repositories};
use spillway::enroll;
use spillway::failure::{failed, Failure};
use spillway::github::{self, DeviceFlow};
use spillway::github_app;
use spillway::operator::Passphrase;
use spillway::own_key;
use spillway::transport::Program;
use spillway::{programs, release};
use spillway_common::envelope::Event;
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
    /// Where the address leads, as `ssh` understands it.
    target: Target,
    fingerprint: String,
    version: String,
    /// Why every action would be refused.
    blocked: Option<String>,
}

#[derive(Serialize)]
struct Target {
    user: String,
    server: String,
    port: String,
}

impl Offered {
    fn new(name: &str, address: &str, found: enroll::Offered) -> Self {
        let enroll::Resolved { user, server, port } = found.resolved;
        Self {
            name: name.into(),
            address: address.into(),
            target: Target { user, server, port },
            fingerprint: found.fingerprint,
            blocked: client::compatible(&found.version)
                .err()
                .map(|p| plain(&p.text())),
            version: plain(&found.version.version),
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
    /// Whether the app may create repositories; `null` when GitHub does not say.
    creates: Option<bool>,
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
pub(crate) struct Checked {
    passed: Passed,
}

#[derive(Serialize)]
pub(crate) struct WorkstationKey {
    /// `null`: this account has none at a usual place.
    public_key: Option<String>,
}

/// The pages of GitHub the operator acts on. The view names one, and never gives an address.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Page {
    /// Add a deploy key to `repository`.
    DeployKey,
    /// Add the key of this workstation to the account.
    SshKey,
    /// The installations of the apps, where repositories are chosen.
    Installations,
    /// The permissions of the operator's app.
    Permissions,
    /// The form for a new app, filled in.
    NewApp,
    /// Where the code of a link is typed.
    Device,
    /// The apps of the account.
    Apps,
}

fn app_name() -> Option<String> {
    let installations = github::installations(&deploy::token().ok()?).ok()?;
    let app = installations.into_iter().find_map(|i| i.app)?;
    deploy::is_name(&app).then_some(app)
}

impl Page {
    fn address(self, repository: Option<&str>) -> Result<String, CommandError> {
        let path = match (self, repository) {
            (Self::DeployKey, Some(repository)) => {
                format!("{}/settings/keys/new", deploy::full_name(repository)?)
            }
            (Self::SshKey, None) => "settings/ssh/new".into(),
            (Self::Installations, None) => "settings/installations".into(),
            // The list of the apps, when GitHub does not name it.
            (Self::Permissions, None) => match app_name() {
                Some(app) => format!("settings/apps/{app}/permissions"),
                None => "settings/apps".into(),
            },
            (Self::NewApp, None) => {
                let since = SystemTime::now().duration_since(UNIX_EPOCH);
                return Ok(github_app::new_app(since.map_or(0, |d| d.subsec_nanos())));
            }
            (Self::Device, None) => return Ok(github_app::DEVICE.into()),
            (Self::Apps, None) => return Ok(github_app::APPS.into()),
            _ => return Err(invalid("a repository goes with the page 'deploy-key' only")),
        };
        Ok(format!("https://github.com/{path}"))
    }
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
    undecided: Vec<String>,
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
        Self {
            subject: failure.subject.map(|s| plain(&s)),
            ..Self::new(&failure.code, failure.message)
        }
    }
}

fn home() -> Option<PathBuf> {
    std::env::home_dir().filter(|h| h.is_absolute())
}

/// `None`: the key has none. One that cannot be given to `ssh` is never taken for that.
fn optional(passphrase: Option<String>) -> Result<Option<Passphrase>, CommandError> {
    passphrase
        .map(|text| Passphrase::new(text).ok_or_else(|| invalid("this passphrase cannot be used")))
        .transpose()
}

fn invalid(message: impl AsRef<str>) -> CommandError {
    CommandError::new("invalid_request", message)
}

/// Held while a repository is deployed: two runs would share its temporary clone.
pub(crate) struct Deploying<'a>(&'a Mutex<BTreeSet<String>>, String);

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
        Ok(Offered::new(name, address, found))
    }

    /// Pins the key whose fingerprint the operator confirmed, and no other.
    pub(crate) fn environment_add(
        &self,
        name: &str,
        address: &str,
        fingerprint: &str,
    ) -> Result<Offered, CommandError> {
        let (_, added) = enroll::add(&self.config, name, address, |offered| {
            let found = &offered.fingerprint;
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
        Ok(Offered::new(name, address, added))
    }

    pub(crate) fn github_status(&self) -> Result<Linked, CommandError> {
        if !github::is_linked().map_err(github::failure)? {
            return Ok(Linked { login: None });
        }
        let login = github::linked(&deploy::state_folder()?)
            .and_then(|token| github::login(&token))
            .map_err(github::link_failure)?;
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
        github::keychain_ready().map_err(github::failure)?;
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
        github::store(&session).map_err(github::failure)?;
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

    pub(crate) fn listed(&self, name: &str) -> Result<Environment, CommandError> {
        Environment::listed(&self.config, name)
            .map_err(|e| CommandError::new("local_data", e))?
            .ok_or_else(|| invalid(format!("no environment is named '{name}'")))
    }

    /// One thing a deployment needs, looked at without changing anything.
    pub(crate) fn project_check(
        &self,
        check: Check,
        environment: &str,
        wanted: Wanted,
    ) -> Result<Checked, CommandError> {
        let environment = self.listed(environment)?;
        let version = spillway_common::version();
        let passed = checks::run(check, &environment, wanted, version, &Actor::Operator)?;
        Ok(Checked { passed })
    }

    /// Installs `spillway-project` for this account, from the release of this version.
    pub(crate) fn project_tool_install(&self) -> Result<(), CommandError> {
        release::install(programs::PROJECT)?;
        Ok(())
    }

    /// The accounts a repository can be created for.
    pub(crate) fn github_owners(&self) -> Result<Vec<Owner>, CommandError> {
        Ok(deploy::owners()?)
    }

    pub(crate) fn github_page(
        &self,
        page: Page,
        repository: Option<&str>,
    ) -> Result<(), CommandError> {
        self.fleet
            .open_url(&page.address(repository)?)
            .map_err(|why| CommandError::new("failed", why))
    }

    /// Makes this account know the host keys GitHub publishes, so that `git` can reach it.
    pub(crate) fn github_trust(&self) -> Result<(), CommandError> {
        let home = home().ok_or_else(|| failed("cannot find the home folder"))?;
        checks::trust_github(&deploy::token()?, &home)?;
        Ok(())
    }

    /// The public half of the SSH key of this account, to add to GitHub.
    pub(crate) fn workstation_key(&self) -> Result<WorkstationKey, CommandError> {
        Ok(WorkstationKey {
            public_key: home().and_then(|home| checks::public_key(&home)),
        })
    }

    /// Creates the SSH key of this account, protected by `passphrase` if there is one.
    pub(crate) fn workstation_key_create(
        &self,
        passphrase: Option<String>,
    ) -> Result<WorkstationKey, CommandError> {
        Ok(WorkstationKey {
            public_key: Some(own_key::create(optional(passphrase)?)?),
        })
    }

    /// Keeps the passphrase of the key that GitHub waits for, until the application ends.
    pub(crate) fn workstation_key_open(
        &self,
        passphrase: Option<String>,
    ) -> Result<(), CommandError> {
        let passphrase = optional(passphrase)?.ok_or_else(|| {
            CommandError::new(
                "passphrase_required",
                "the passphrase of the SSH key is needed",
            )
        })?;
        Ok(own_key::open(passphrase)?)
    }

    /// Writes the public key that is missing next to a private key.
    pub(crate) fn workstation_key_recover(
        &self,
        passphrase: Option<String>,
    ) -> Result<WorkstationKey, CommandError> {
        Ok(WorkstationKey {
            public_key: Some(own_key::recover(optional(passphrase)?)?),
        })
    }

    pub(crate) fn project_create(
        &self,
        environment: &str,
        name: &str,
        owner: Option<&str>,
        public: bool,
        described: bool,
    ) -> Result<Ready, CommandError> {
        let environment = self.listed(environment)?;
        let _running = Deploying::start(&self.ongoing.deploying, name)?;
        let mut notes = Notes::default();
        let owner = owner.filter(|o| !o.is_empty());
        if described {
            let owner = owner.ok_or_else(|| invalid("a brief goes with an owner"))?;
            brief::complete(&format!("{owner}/{name}"))?;
        }
        let full = deploy::create(
            &environment,
            owner,
            name,
            !public,
            None,
            &Actor::Operator,
            &mut notes,
        )?;
        // First: whatever fails next, the repository has a deployment to go on with. Creating
        // again then only finishes this.
        let deployment = deploy::begin(&environment.name, &full)?;
        brief::created(&full, described)?;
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
            undecided: done.undecided,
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

    pub(crate) fn running(&self, repository: &str) -> Result<Deploying<'_>, CommandError> {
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
        github::forget().map_err(github::failure)?;
        Ok(())
    }

    pub(crate) fn github_repositories(&self, page: u32) -> Result<Repositories, CommandError> {
        Ok(deploy::repositories(page)?)
    }
}
