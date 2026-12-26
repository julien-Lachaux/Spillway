//! The mode of the agents of a project: read from its definition on GitHub, and changed by a
//! pull request. Both are [`spillway::mode`], as `spillway project mode` uses them.

use serde::Serialize;
use spillway::deploy;
use spillway::failure::usage;
use spillway::mode::{self, Mode};
use spillway::proposal::Pending;
use spillway_project::definition::ISOLATIONS;

use crate::app::{lock, App};
use crate::github_repository::linked;
use crate::{CommandError, Fleet};

/// The mode of a repository, and those that may be asked for.
#[derive(Debug, Serialize)]
pub(crate) struct Offered {
    #[serde(flatten)]
    mode: Mode,
    /// The modes this version can provide.
    modes: &'static [&'static str],
}

#[derive(Debug, Serialize)]
pub(crate) struct Requested {
    /// `None`: the default branch already says so.
    pull_request: Option<Pending>,
}

impl<F: Fleet> App<F> {
    pub(crate) fn agent_mode(&self, repository: &str) -> Result<Offered, CommandError> {
        let repository = deploy::full_name(repository)?;
        linked()?;
        Ok(Offered {
            mode: mode::read(repository)?,
            modes: &ISOLATIONS,
        })
    }

    /// Opens a pull request; the default branch is never written.
    pub(crate) fn agent_mode_change(
        &self,
        repository: &str,
        isolation: &str,
        image: Option<&str>,
    ) -> Result<Requested, CommandError> {
        let repository = deploy::full_name(repository)?;
        if !ISOLATIONS.contains(&isolation) {
            return Err(usage(format!("the mode is one of: {}", ISOLATIONS.join(", "))).into());
        }
        linked()?;
        let _one = lock(&self.mode_change);
        Ok(Requested {
            pull_request: mode::change(repository, isolation, image)?,
        })
    }
}
