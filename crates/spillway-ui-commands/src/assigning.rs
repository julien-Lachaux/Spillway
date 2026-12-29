//! Giving a project that was just deployed to the orchestrator the operator chose for new ones, as
//! `spillway orchestrator assign` does. It comes after the deployment, which stays done when this
//! fails. Nothing starts by it: the rules of a project are off until the operator enables them.

use serde::Serialize;
use serde_json::{json, Map};
use spillway::deploy;
use spillway::environments::LOCAL;
use spillway::publish;
use spillway::transport::Program;
use spillway_common::repository::RepositoryList;

use crate::app::App;
use crate::{settings, CommandError, Fleet};

#[derive(Serialize)]
pub(crate) struct Assigned {
    /// The environment of the orchestrator that manages the project. `None`: the workstation has
    /// none, and no other was chosen.
    orchestrator: Option<String>,
    /// It managed a project of this name before.
    already: bool,
}

fn refusal(code: &str, subject: &str, message: impl AsRef<str>) -> CommandError {
    CommandError {
        subject: Some(subject.into()),
        ..CommandError::new(code, message)
    }
}

impl<F: Fleet> App<F> {
    pub(crate) fn project_assign(
        &self,
        environment: &str,
        repository: &str,
    ) -> Result<Assigned, CommandError> {
        deploy::full_name(repository)?;
        self.usable(environment)?;
        let project = self.short_name(environment, repository)?;
        let chosen = settings::load(&self.config)?.defaults.orchestrator;
        let target = if chosen.is_empty() { LOCAL } else { &chosen };

        let all = self.orchestrators()?;
        if let Some(found) = all.iter().find(|o| o.projects.contains(&project)) {
            return Ok(Assigned {
                orchestrator: Some(found.environment.clone()),
                already: true,
            });
        }
        let Some(orchestrator) = all.iter().find(|o| o.environment == target) else {
            if chosen.is_empty() {
                return Ok(Assigned {
                    orchestrator: None,
                    already: false,
                });
            }
            return Err(refusal(
                "orchestrator_missing",
                target,
                format!("{target} does not have the role orchestrator"),
            ));
        };
        if environment == LOCAL && target != LOCAL {
            return Err(refusal(
                "orchestrator_elsewhere",
                target,
                "'local' is another machine for this orchestrator",
            ));
        }
        self.usable_orchestrator(target)?;
        if orchestrator.state == "stopped" {
            return Err(refusal(
                "orchestrator_stopped",
                target,
                "this orchestrator does not run: nothing can be given to it",
            ));
        }
        // Two orchestrators must never manage the same project.
        let silent =
            |o: &&crate::reads::Orchestrator| o.environment != target && o.state == "unknown";
        let silent = all.iter().find(silent).map(|o| o.environment.clone());
        // One that never answered may hold an orchestrator too.
        let environments = self.environments()?;
        let unread = environments
            .iter()
            .filter(|s| s.info.is_none())
            .find_map(|s| s.name.clone());
        if let Some(silent) = silent.or(unread) {
            return Err(refusal(
                "orchestrator_silent",
                &silent,
                "cannot check that this orchestrator does not manage the project",
            ));
        }
        let args = json!({"project": project, "environments": [environment]});
        let done = self.task_command(target, "project.assign", args);
        self.changed();
        done.map_err(|error| match error.code.as_str() {
            "not_configured" => refusal("orchestrator_unconfigured", target, &error.message),
            _ => error,
        })?;
        Ok(Assigned {
            orchestrator: Some(target.into()),
            already: false,
        })
    }

    /// What an orchestrator calls the clone of a repository: its name without its group.
    fn short_name(&self, environment: &str, repository: &str) -> Result<String, CommandError> {
        let listed = self
            .fleet
            .call(environment, Program::Env, "repo.list", Map::new())?;
        let listed: RepositoryList =
            serde_json::from_value(listed).map_err(|_| CommandError::answer())?;
        listed
            .repositories
            .iter()
            .find(|r| {
                publish::on_github(&r.remote).is_some_and(|r| r.eq_ignore_ascii_case(repository))
            })
            .and_then(|r| r.project.rsplit('/').next())
            .map(String::from)
            .ok_or_else(|| {
                CommandError::new("unknown_project", "this environment has no clone of it")
            })
    }
}
