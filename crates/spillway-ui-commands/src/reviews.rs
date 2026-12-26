//! The two reviews a project requires, chosen among the jobs of its CI on GitHub. Reading them
//! needs no more than the content of the repository; the choice goes through a pull request.

use std::thread;

use serde::Serialize;
use serde_json::Value;
use spillway::deploy;
use spillway::failure::{coded, failed};
use spillway::github::{self, Token};
use spillway::proposal::{self, Change, Pending};
use spillway_project::definition::{
    github_settings, set_reviews, GithubSettings, ReviewChecks, DEFINITION_PATH,
};
use spillway_routing::plain;

use crate::app::App;
use crate::github_repository::linked;
use crate::workflows::{jobs, File, Found, Job, FOLDER};
use crate::{CommandError, Fleet};

/// Every branch made here starts with it.
const BRANCH: &str = "spillway/reviews-";
/// Files read, and the largest one, in bytes: a workflow is far below both.
const MAX_FILES: usize = 60;
const MAX_FILE_BYTES: u64 = 256 * 1024;
/// Files asked for at the same time.
const AT_ONCE: usize = 8;

/// The names of the two checks.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct Names {
    code: String,
    security: String,
}

impl From<ReviewChecks> for Names {
    fn from(checks: ReviewChecks) -> Self {
        Self {
            code: checks.code,
            security: checks.security,
        }
    }
}

/// What the choice is made from, all of it on the default branch.
#[derive(Debug, Serialize)]
pub(crate) struct Reviews {
    /// Those the project requires now.
    current: Names,
    /// Those it requires when it names none.
    defaults: Names,
    jobs: Vec<Job>,
    /// The files whose jobs are not in the list.
    unread: Vec<String>,
    /// A change that waits for its review.
    pending: Option<Pending>,
    /// Those it asks for; `null`: nothing waits, or its definition cannot be read.
    asked: Option<Names>,
}

/// The names that can be put in an address as they are.
fn simple(name: &str) -> bool {
    !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// The jobs of the CI, on the default branch. A repository without a workflow has none.
fn read_jobs(token: &Token, repository: &str) -> Result<Found, CommandError> {
    let answer =
        github::get(token, &format!("/repos/{repository}/contents/{FOLDER}")).map_err(failed)?;
    let entries = match (answer.status, answer.body.as_array()) {
        (404, _) => return Ok(Found::default()),
        (200, Some(entries)) => entries,
        // The folder is a file: GitHub runs nothing.
        (200, None) => return Ok(Found::default()),
        _ => return Err(failed(answer.why()).into()),
    };
    let named = |entry: &Value| -> Option<(String, bool)> {
        let name = entry["name"].as_str()?;
        let workflow = name.ends_with(".yml") || name.ends_with(".yaml");
        let readable = entry["type"] == "file"
            && entry["size"]
                .as_u64()
                .is_some_and(|size| size <= MAX_FILE_BYTES)
            && simple(name);
        (workflow && entry["type"] != "dir").then(|| (name.to_string(), readable))
    };
    let (mut asked, mut unread) = (Vec::new(), Vec::new());
    for (name, readable) in entries.iter().filter_map(named) {
        if readable && asked.len() < MAX_FILES {
            asked.push(name);
        } else {
            unread.push(plain(&name));
        }
    }
    let read = |name: &String| github::file(token, repository, &format!("{FOLDER}/{name}"));
    let mut files = Vec::new();
    for some in asked.chunks(AT_ONCE) {
        let answers: Vec<_> = thread::scope(|scope| {
            let running: Vec<_> = some.iter().map(|name| scope.spawn(|| read(name))).collect();
            running.into_iter().map(|one| one.join()).collect()
        });
        for (name, answer) in some.iter().zip(answers) {
            let text = answer
                .map_err(|_| CommandError::answer())?
                .map_err(failed)?;
            match text {
                Some(text) => files.push(File {
                    name: name.clone(),
                    text,
                }),
                None => unread.push(plain(name)),
            }
        }
    }
    let mut found = jobs(&files);
    unread.append(&mut found.unread);
    found.unread = unread;
    Ok(found)
}

fn settings(text: &str) -> Result<GithubSettings, CommandError> {
    Ok(github_settings(text).map_err(|problems| proposal::refused(&problems))?)
}

impl<F: Fleet> App<F> {
    /// The reviews of today, and the jobs of the CI they can be chosen from.
    pub(crate) fn github_reviews(&self, repository: &str) -> Result<Reviews, CommandError> {
        let repository = deploy::full_name(repository)?;
        let token = linked()?;
        let current = settings(&proposal::definition(&token, repository)?)?.reviews;
        let pending = proposal::pending(&token, repository, BRANCH)?;
        // Only shown: a pull request that cannot be read does not hide the rest.
        let asked = pending
            .as_ref()
            .and_then(|p| proposal::proposed(&token, repository, p.number).ok()?)
            .and_then(|text| settings(&text).ok())
            .map(|s| s.reviews.into());
        let found = read_jobs(&token, repository)?;
        Ok(Reviews {
            current: current.into(),
            defaults: ReviewChecks::default().into(),
            jobs: found.jobs,
            unread: found.unread,
            pending,
            asked,
        })
    }

    /// Ask for these two jobs by a pull request. They are looked for in the CI again: a name that
    /// no job reports would block every merge.
    pub(crate) fn github_reviews_change(
        &self,
        repository: &str,
        code: &str,
        security: &str,
    ) -> Result<Pending, CommandError> {
        let repository = deploy::full_name(repository)?;
        let token = linked()?;
        if settings(&proposal::definition(&token, repository)?)?
            .reviews
            .names()
            == [code, security]
        {
            return Err(CommandError::new(
                "invalid_request",
                "the project already requires these two reviews",
            ));
        }
        proposal::none_pending(&token, repository, BRANCH)?;
        let found = read_jobs(&token, repository)?;
        for name in [code, security] {
            let job = found.jobs.iter().find(|job| job.name == name);
            if !job.is_some_and(|job| job.reason.is_none()) {
                return Err(coded(
                    "review_job_refused",
                    "this job is not in the CI of the default branch, or cannot be required",
                )
                .into());
            }
        }
        // The names come from the repository: they stay out of the texts, where GitHub would read
        // mentions and links.
        let body = format!(
            "Sets `github.reviews` in `{DEFINITION_PATH}`: the two jobs of the CI that review the \
             code and its security.\n\nOnce this is merged, the ruleset on GitHub still requires \
             the former names: update it too.\n\nOpened from the Spillway application."
        );
        let change = Change {
            kind: "reviews",
            branch: &format!("{BRANCH}jobs"),
            title: "chore: choose the two required reviews",
            body: &body,
            paths: &[DEFINITION_PATH],
        };
        let edit = |text: &str| {
            set_reviews(text, code, security).map_err(|problems| proposal::refused(&problems))
        };
        Ok(proposal::propose(&token, repository, &change, |clone| {
            proposal::edit_definition(clone, edit)
        })?)
    }
}
