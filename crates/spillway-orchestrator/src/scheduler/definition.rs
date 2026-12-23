//! What a project's definition at the base branch changes in the scheduling: which agents are
//! active and the default language. Read with `project.definition`.

use serde_json::json;
use spillway_project::catalog;

use super::Scheduler;
use crate::environments::CallError;

#[derive(Debug, Default)]
pub(super) struct Definition {
    pub language: Option<String>,
    /// `None`: no definition file, nothing is turned off.
    agents: Option<Vec<String>>,
}

impl Definition {
    pub fn active(&self, agent: &str) -> bool {
        self.agents
            .as_ref()
            .is_none_or(|a| a.iter().any(|k| k == agent))
    }
}

pub(super) fn read(
    scheduler: &Scheduler<'_>,
    environment: &str,
    repository: &str,
    base: &str,
) -> Result<Definition, String> {
    let args = json!({"project": repository, "base": base});
    let answer = scheduler
        .call(environment, "project.definition", args)
        .map_err(|e| match e {
            CallError::Unreachable(why) => format!("no answer: {why}"),
            CallError::Refused(e) => format!("{}: {}", e.code, e.message),
        })?;
    let Some(text) = answer["definition"].as_str() else {
        return Ok(Definition::default());
    };
    let table: toml::Table = text
        .parse()
        .map_err(|_| "the project definition is not valid TOML".to_string())?;
    let value = serde_json::to_value(table).map_err(|e| e.to_string())?;
    let language = value["languages"][0]
        .as_str()
        .filter(|l| spillway_log::fields::language(l).is_ok())
        .map(String::from);
    let agents = catalog::deduce(&value)
        .into_iter()
        .filter(|item| item.active)
        .map(|item| item.key.to_string())
        .collect::<Vec<_>>();
    Ok(Definition {
        language,
        agents: Some(agents),
    })
}
