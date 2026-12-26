//! The groups of projects (`specs/spec-groups.md`): the values each environment keeps, written on
//! all of them at once, and the shared context, cloned on one at a time.

use std::thread;

use serde::Serialize;
use serde_json::{json, Map, Value};
use spillway::client;
use spillway::transport::Program;
use spillway_common::environment::Role;
use spillway_common::group::{is_description, is_new_name, SavedGroup};
use spillway_common::repository::PreparedKey;
use spillway_routing::plain;
use spillway_ui_data::{groups, projects, KnownGroup};

use crate::app::App;
use crate::{CommandError, Fleet};

/// What one environment did with the values of a group.
#[derive(Debug, Serialize)]
pub(crate) struct Saved {
    environment: String,
    error: Option<CommandError>,
    /// Fingerprint of a key to delete on the forge.
    removed_key: Option<String>,
}

/// The deploy key to add on the forge before the context can be cloned. Reading is enough.
#[derive(Debug, Serialize)]
pub(crate) struct ContextKey {
    /// Where the forge takes it.
    page: String,
    title: String,
    public_key: String,
    fingerprint: String,
}

fn invalid(message: &str) -> CommandError {
    CommandError::new("invalid_request", message)
}

/// `owner/repo` on GitHub, or `<forge>/<owner>/<repo>` as the environments write it. The
/// environment checks the whole address again.
struct Context {
    host: &'static str,
    path: String,
}

impl Context {
    fn parse(text: &str) -> Result<Self, CommandError> {
        let (host, path) = match text.split_once('/') {
            Some(("github", path)) if path.contains('/') => ("github.com", path),
            Some(("gitlab", path)) if path.contains('/') => ("gitlab.com", path),
            _ => ("github.com", text),
        };
        let parts: Vec<&str> = path.split('/').collect();
        let good = |part: &&str| {
            !part.is_empty()
                && !part.starts_with(['.', '-'])
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        };
        let deep = if host == "github.com" { 2..=2 } else { 2..=20 };
        if !deep.contains(&parts.len()) || !parts.iter().all(good) {
            return Err(invalid("the shared context is written owner/repository"));
        }
        Ok(Self {
            host,
            path: path.into(),
        })
    }

    fn url(&self) -> String {
        format!("https://{}/{}", self.host, self.path)
    }

    fn keys_page(&self) -> String {
        match self.host {
            "github.com" => format!("{}/settings/keys/new", self.url()),
            _ => format!("{}/-/settings/repository", self.url()),
        }
    }
}

fn arguments(pairs: &[(&str, Value)]) -> Map<String, Value> {
    let pairs = pairs.iter().map(|(k, v)| (k.to_string(), v.clone()));
    pairs.collect()
}

impl<F: Fleet> App<F> {
    pub(crate) fn groups(&self) -> Result<Vec<KnownGroup>, CommandError> {
        Ok(groups(&self.environments()?))
    }

    /// `group.set` on every environment that holds projects. Fails when none did it.
    pub(crate) fn group_save(
        &self,
        name: &str,
        description: &str,
        context: Option<&str>,
        create: bool,
    ) -> Result<Vec<Saved>, CommandError> {
        let description = description.trim();
        if !is_description(description) {
            return Err(invalid(
                "the description is one line of at most 500 characters",
            ));
        }
        let context = context.map(Context::parse).transpose()?;
        let environments = self.environments()?;
        let exists = groups(&environments).iter().any(|g| g.name == name);
        if create {
            if !is_new_name(name) {
                return Err(invalid(
                    "a group name has lowercase letters, digits and '-', and starts with a \
                     letter or a digit",
                ));
            }
            if exists || projects(&environments).iter().any(|p| p.id == name) {
                return Err(CommandError::new(
                    "name_taken",
                    "a group or a project already has this name",
                ));
            }
        } else if !exists {
            return Err(invalid("no group has this name"));
        }
        let args = arguments(&[
            ("name", json!(name)),
            ("description", json!(description)),
            ("context", json!(context.as_ref().map(Context::url))),
        ]);
        let holders: Vec<&str> = environments
            .iter()
            .filter(|e| e.has_role(Role::Dev))
            .filter_map(|e| e.name.as_deref())
            .collect();
        let set = |environment: &str| -> Result<SavedGroup, CommandError> {
            self.usable(environment)?;
            let done = self
                .fleet
                .call(environment, Program::Env, "group.set", args.clone())?;
            Ok(client::typed(done)?)
        };
        let done: Vec<Saved> = thread::scope(|scope| {
            let calls: Vec<_> = holders
                .iter()
                .map(|name| (name, scope.spawn(|| set(name))))
                .collect();
            let saved = calls.into_iter().map(|(name, call)| {
                let done = call
                    .join()
                    .unwrap_or_else(|_| Err(CommandError::new("internal", "internal error")));
                let (error, removed_key) = match done {
                    Ok(saved) => (None, saved.removed_key.map(|k| plain(&k))),
                    Err(error) => (Some(error), None),
                };
                Saved {
                    environment: name.to_string(),
                    error,
                    removed_key,
                }
            });
            saved.collect()
        });
        // Even a failure may have changed something.
        self.changed();
        if done.iter().all(|s| s.error.is_some()) {
            let first = done.into_iter().find_map(|s| s.error);
            return Err(first.unwrap_or_else(|| {
                CommandError::new("no_environment", "no environment holds projects")
            }));
        }
        Ok(done)
    }

    /// Clone or update the shared context on one environment. `context` is what the operator saw:
    /// nothing is fetched when an environment says something else, this one or another. Answers
    /// with the deploy key when the forge does not accept it yet.
    pub(crate) fn group_sync(
        &self,
        environment: &str,
        group: &str,
        context: &str,
    ) -> Result<Option<ContextKey>, CommandError> {
        let wanted = Context::parse(context)?;
        self.usable(environment)?;
        let known = self.groups()?;
        let agreed = known
            .iter()
            .find(|g| g.name == group)
            .and_then(KnownGroup::agreed)
            .and_then(|v| v.context.as_deref())
            .and_then(|c| Context::parse(c).ok());
        if !agreed.is_some_and(|c| c.url().eq_ignore_ascii_case(&wanted.url())) {
            return Err(CommandError::new(
                "values_differ",
                "the environments do not agree on the shared context of this group",
            ));
        }
        let call = |command: &str, args| {
            let done = self.fleet.call(environment, Program::Env, command, args);
            self.changed();
            done
        };
        let prepare = arguments(&[("url", json!(wanted.url()))]);
        let key: PreparedKey = client::typed(call("repo.prepare", prepare)?)?;
        if !key.read {
            return Ok(Some(ContextKey {
                page: wanted.keys_page(),
                title: plain(&key.key_title),
                public_key: plain(&key.public_key),
                fingerprint: plain(&key.fingerprint),
            }));
        }
        let sync = arguments(&[("name", json!(group)), ("context", json!(wanted.url()))]);
        call("group.sync", sync)?;
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_context_is_a_repository_of_a_known_forge() {
        for (text, url) in [
            ("acme/context", "https://github.com/acme/context"),
            ("github/acme/context", "https://github.com/acme/context"),
            (
                "gitlab/acme/sub/context",
                "https://gitlab.com/acme/sub/context",
            ),
            // An owner of that name on GitHub.
            ("gitlab/context", "https://github.com/gitlab/context"),
        ] {
            assert_eq!(Context::parse(text).unwrap().url(), url);
        }
        for bad in [
            "",
            "context",
            "a/b/c",
            "bitbucket/a/b",
            "https://github.com/a/b",
            "a/b?x",
            "a/..",
            "-a/b",
            "a/b c",
            "gitlab/a//b",
            "u:p@github.com/a/b",
        ] {
            assert!(Context::parse(bad).is_err(), "{bad}");
        }
    }
}
