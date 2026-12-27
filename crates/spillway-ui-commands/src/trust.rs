//! The repositories the operator trusts on an environment (`specs/spec-hostile-agent.md`, "The
//! list of trusted repositories"): read beside its clones, and changed under the operator account.

use std::thread;

use serde::Serialize;
use serde_json::Map;
use spillway::client;
use spillway::transport::Program;
use spillway_common::repository::{Repository, TrustedRepositories};
use spillway_routing::plain;
use spillway_ui_data::{Event, Fact};

use crate::app::{lock, now, App};
use crate::reads::argument;
use crate::rules::{mode_of, Mode};
use crate::snapshots::{ask, time};
use crate::{CommandError, Fleet};

/// Questions put to an environment at once.
const AT_ONCE: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct OfRepository {
    /// `<host of the forge>/<owner>/<repo>`: what `trust_change` takes.
    repository: String,
    /// Its clone there; `None`: trusted, and not on the environment.
    project: Option<String>,
    trusted: bool,
    /// At its base branch; `None`: not known.
    mode: Option<Mode>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Trust {
    /// Why the environment cannot use its list: nothing is trusted then.
    problem: Option<String>,
    repositories: Vec<OfRepository>,
}

/// `github.com/owner/repo`, from `github/owner/repo` and the host of the forge.
fn identity(repository: &Repository) -> String {
    let path = repository
        .remote
        .split_once('/')
        .map_or("", |(_, path)| path);
    plain(&format!("{}/{path}", repository.forge))
}

fn has(list: &TrustedRepositories, repository: &str) -> bool {
    let mut names = list.repositories.iter();
    names.any(|name| name.eq_ignore_ascii_case(repository))
}

/// The clones first, as the environment gives them, then what is trusted and not there.
fn joined(list: &TrustedRepositories, clones: Vec<(Repository, Option<Mode>)>) -> Trust {
    let mut repositories: Vec<OfRepository> = clones
        .into_iter()
        .map(|(clone, mode)| {
            let repository = identity(&clone);
            OfRepository {
                trusted: has(list, &repository),
                project: Some(plain(&clone.project)),
                repository,
                mode,
            }
        })
        .collect();
    for name in list.repositories.iter().map(|name| plain(name)) {
        if !repositories
            .iter()
            .any(|r| r.repository.eq_ignore_ascii_case(&name))
        {
            repositories.push(OfRepository {
                repository: name,
                project: None,
                trusted: true,
                mode: None,
            });
        }
    }
    Trust {
        problem: list.problem.as_deref().map(plain),
        repositories,
    }
}

impl<F: Fleet> App<F> {
    pub(crate) fn trusted_repositories(&self, environment: &str) -> Result<Trust, CommandError> {
        self.usable(environment)?;
        let fleet = &self.fleet;
        let list: TrustedRepositories = ask(fleet, environment, "trust.list", Map::new(), None)?;
        let key = Some("repositories");
        let clones: Vec<Repository> = ask(fleet, environment, "repo.list", Map::new(), key)?;
        let mut found = Vec::new();
        for some in clones.chunks(AT_ONCE) {
            let modes: Vec<Option<Mode>> = thread::scope(|scope| {
                let asked: Vec<_> = some
                    .iter()
                    .map(|c| scope.spawn(|| mode_of(fleet, environment, &c.project)))
                    .collect();
                let answers = asked.into_iter().map(|a| a.join().unwrap_or_default());
                answers.collect()
            });
            found.extend(some.iter().cloned().zip(modes));
        }
        Ok(joined(&list, found))
    }

    /// Add a repository to the list of one environment, or take it out.
    pub(crate) fn trust_change(
        &self,
        environment: &str,
        repository: &str,
        trusted: bool,
        passphrase: Option<String>,
    ) -> Result<(), CommandError> {
        self.usable(environment)?;
        let command = if trusted { "trust.add" } else { "trust.remove" };
        let args = argument("repository", repository);
        let answer = if self.is_remote(environment)? {
            let (key, unlock) = self.operator_key(passphrase)?;
            self.fleet
                .operator_call(environment, &key, &unlock, Program::Env, command, args)?
        } else {
            self.fleet.call(environment, Program::Env, command, args)?
        };
        self.changed();
        let list: TrustedRepositories = client::typed(answer)?;
        if has(&list, repository) != trusted {
            return Err(CommandError::answer());
        }
        let repository = plain(repository);
        let fact = if trusted {
            Fact::RepositoryTrusted { repository }
        } else {
            Fact::RepositoryUntrusted { repository }
        };
        let at = now();
        if let Some(date) = time(at) {
            let event = Event {
                at: date,
                environment: environment.into(),
                fact,
            };
            lock(&self.store).add_events(&[event], at)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn clone(project: &str, forge: &str, remote: &str) -> Repository {
        serde_json::from_value(json!({
            "project": project, "forge": forge, "dir": "/r", "remote": remote,
            "default_branch": "main", "key": {"fingerprint": null}, "has_up_command": false,
            "min_version": null, "last_fetch": null,
        }))
        .unwrap()
    }

    #[test]
    fn clones_are_matched_by_their_repository_and_what_is_absent_is_named() {
        let list = serde_json::from_value(json!({
            "repositories": ["github.com/Acme/Demo", "gitlab.com/a/b/c", "github.com/acme/old"],
            "source": "operator", "shared": true, "problem": null,
        }))
        .unwrap();
        let found = joined(
            &list,
            vec![
                (clone("demo", "github.com", "github/acme/demo"), None),
                (
                    clone("c", "gitlab.com", "gitlab/a/b/c"),
                    Some(Mode::Sandbox),
                ),
                // Another repository of the same name.
                (clone("x/demo", "gitlab.com", "gitlab/acme/demo"), None),
            ],
        );
        let shown: Vec<_> = found
            .repositories
            .iter()
            .map(|r| (r.repository.as_str(), r.project.as_deref(), r.trusted))
            .collect();
        assert_eq!(
            shown,
            [
                ("github.com/acme/demo", Some("demo"), true),
                ("gitlab.com/a/b/c", Some("c"), true),
                ("gitlab.com/acme/demo", Some("x/demo"), false),
                ("github.com/acme/old", None, true),
            ]
        );
    }
}
