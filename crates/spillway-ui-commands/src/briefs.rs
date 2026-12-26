//! Describing a project with a brief: the functions of the `spillway` library, for the view.
//! The words of a model are cleaned like any other text that comes from elsewhere.

use serde::Serialize;
use spillway::brief::{self, Content, Paused, Reading, Status};
use spillway::proposal::Pending;
use spillway_routing::plain;

use crate::app::App;
use crate::{CommandError, Fleet};

#[derive(Serialize)]
pub(crate) struct Dropped {
    dropped: bool,
}

fn shown(mut reading: Reading) -> Reading {
    for problem in &mut reading.problems {
        for text in [
            &mut problem.pointer,
            &mut problem.message,
            &mut problem.hint,
        ] {
            *text = plain(text);
        }
    }
    // Neither the key of a point nor the text a person typed: they are sent back as they are.
    for question in reading
        .points
        .iter_mut()
        .filter_map(|p| p.question.as_mut())
    {
        *question = plain(question);
    }
    for word in reading.commands.iter_mut().flat_map(|c| &mut c.words) {
        *word = plain(word);
    }
    reading
}

impl<F: Fleet> App<F> {
    pub(crate) fn briefs(&self) -> Result<Vec<Paused>, CommandError> {
        Ok(brief::paused()?)
    }

    pub(crate) fn brief_start(
        &self,
        repository: &str,
        environment: &str,
        public: bool,
    ) -> Result<Reading, CommandError> {
        Ok(shown(brief::start(repository, environment, public)?))
    }

    pub(crate) fn brief_open(&self, repository: &str) -> Result<Reading, CommandError> {
        Ok(shown(brief::open(repository)?))
    }

    pub(crate) fn brief_save(
        &self,
        repository: &str,
        content: Content,
    ) -> Result<Reading, CommandError> {
        Ok(shown(brief::save(repository, content)?))
    }

    pub(crate) fn brief_drop(&self, repository: &str) -> Result<Dropped, CommandError> {
        Ok(Dropped {
            dropped: brief::forget(repository)?,
        })
    }

    /// Pushes a branch: not while the same repository is being deployed or changed.
    pub(crate) fn brief_propose(&self, repository: &str) -> Result<Pending, CommandError> {
        let _running = self.running(repository)?;
        Ok(brief::propose(repository)?)
    }

    pub(crate) fn project_definition(&self, repository: &str) -> Result<Status, CommandError> {
        Ok(brief::status(repository)?)
    }
}
