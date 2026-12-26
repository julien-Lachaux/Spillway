//! The projects of every environment, grouped from their repositories and workspaces.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use spillway_common::repository::Repository;
use spillway_common::workspace::Workspace;

use crate::snapshot::Snapshot;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Copy {
    pub environment: String,
    pub repository: Repository,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Running {
    pub environment: String,
    pub workspace: Workspace,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    /// `[<group>/]<project>`: the same project on every environment.
    pub id: String,
    pub group: Option<String>,
    pub clones: Vec<Copy>,
    pub workspaces: Vec<Running>,
}

fn entry<'a>(found: &'a mut BTreeMap<String, Project>, id: &str) -> &'a mut Project {
    found.entry(id.into()).or_insert_with(|| Project {
        id: id.into(),
        group: id.split_once('/').map(|(group, _)| group.into()),
        clones: Vec::new(),
        workspaces: Vec::new(),
    })
}

/// Sorted by id. An environment without a name has nothing to show.
pub fn projects(environments: &[Snapshot]) -> Vec<Project> {
    let mut found = BTreeMap::new();
    for environment in environments {
        let Some(name) = &environment.name else {
            continue;
        };
        for repository in environment.repositories.iter().flatten() {
            entry(&mut found, &repository.project).clones.push(Copy {
                environment: name.clone(),
                repository: repository.clone(),
            });
        }
        for workspace in environment.workspaces.iter().flatten() {
            entry(&mut found, &workspace.project)
                .workspaces
                .push(Running {
                    environment: name.clone(),
                    workspace: workspace.clone(),
                });
        }
    }
    found.into_values().collect()
}
