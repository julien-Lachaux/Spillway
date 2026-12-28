//! The settings of a repository on GitHub, against what the project expects: read only. The
//! corrections are made by a person on GitHub, where these commands open the right page.

use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use spillway::deploy;
use spillway::failure::failed;
use spillway::github::{self, Rulesets, Token};
use spillway_project::definition::{github_settings, GithubRule, GithubSettings, DEFINITION_PATH};
use spillway_routing::plain;
use spillway_ui_data::{projects, RuleToFix};

use crate::app::{lock, now, App};
use crate::github_rules::{compare, import_file, Compared, State};
use crate::{CommandError, Fleet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Definition {
    Read,
    /// The default branch has no definition.
    Missing,
    /// It does not follow the schema: nothing can be compared.
    Invalid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Reading {
    Read,
    /// The plan of the account has no ruleset for a private repository.
    NotInPlan,
    Refused,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct DefaultBranch {
    expected: Option<String>,
    actual: String,
}

/// What GitHub says of a repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Settings {
    /// The app is installed on it.
    access: bool,
    private: bool,
    default_branch: DefaultBranch,
    definition: Definition,
    /// Whether the rulesets could be read; when not, `rules` is empty and proves nothing.
    rulesets: Reading,
    /// The definition expects at least one ruleset.
    declared: bool,
    rules: Vec<Compared>,
}

/// Settings and when they were read.
#[derive(Serialize)]
pub(crate) struct Observed {
    observed_at: String,
    #[serde(flatten)]
    settings: Settings,
}

impl Observed {
    fn new(at: i64, settings: Settings) -> Result<Self, CommandError> {
        let at = jiff::Timestamp::from_second(at).map_err(|_| CommandError::answer())?;
        Ok(Self {
            observed_at: at.to_string(),
            settings,
        })
    }
}

/// The pages of a repository the view may ask for.
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum RepositoryPage {
    Settings,
    Rules,
    /// One ruleset, by its number.
    Rule,
    /// Where the repositories of the app are chosen.
    Access,
    /// One pull request, by its number.
    Pull,
}

pub(crate) fn linked() -> Result<Token, CommandError> {
    if !github::is_linked().map_err(github::failure)? {
        return Err(CommandError::new(
            "github_not_linked",
            "no GitHub account is linked",
        ));
    }
    Ok(deploy::token()?)
}

/// What the project expects, always from the default branch on GitHub: an agent cannot change it
/// from its workspace.
fn expected(token: &Token, repository: &str) -> Result<(Definition, GithubSettings), CommandError> {
    let text = github::file(token, repository, DEFINITION_PATH).map_err(failed)?;
    Ok(match text.map(|text| github_settings(&text)) {
        None => (Definition::Missing, GithubSettings::default()),
        Some(Err(_)) => (Definition::Invalid, GithubSettings::default()),
        Some(Ok(settings)) => (Definition::Read, settings),
    })
}

/// The app reads any public repository: only its installations say where it has access.
fn has_access(token: &Token, repository: &str) -> Result<bool, String> {
    let owner = repository.split('/').next().unwrap_or_default();
    let installations: Vec<_> = github::installations(token)?
        .into_iter()
        .filter(|i| i.account.eq_ignore_ascii_case(owner))
        .collect();
    Ok(github::repositories(token, &installations)?
        .iter()
        .filter_map(|r| r["full_name"].as_str())
        .any(|name| name.eq_ignore_ascii_case(repository)))
}

fn read(repository: &str) -> Result<Settings, CommandError> {
    let token = linked()?;
    let access = has_access(&token, repository).map_err(failed)?;
    let answer = github::get(&token, &format!("/repos/{repository}")).map_err(failed)?;
    if answer.status == 404 {
        return Err(CommandError::new(
            "no_access",
            "GitHub does not show this repository to the app",
        ));
    }
    let Some(actual) = answer.body["default_branch"].as_str() else {
        return Err(failed(answer.why()).into());
    };
    let (definition, wanted) = expected(&token, repository)?;
    let (rulesets, found) = match github::rulesets(&token, repository).map_err(failed)? {
        Rulesets::Read(found) => (Reading::Read, found),
        Rulesets::NotInPlan => (Reading::NotInPlan, Vec::new()),
        Rulesets::Refused(_) => (Reading::Refused, Vec::new()),
    };
    let rules = if rulesets == Reading::Read && definition != Definition::Invalid {
        compare(&wanted, &found, actual)
            .ok_or_else(|| failed("GitHub's answer is not understood"))?
    } else {
        Vec::new()
    };
    Ok(Settings {
        access,
        private: answer.body["private"] == true,
        default_branch: DefaultBranch {
            expected: wanted.default_branch,
            actual: plain(actual),
        },
        definition,
        rulesets,
        declared: !wanted.rules.is_empty(),
        rules,
    })
}

/// `owner/repo` of a clone whose remote is on GitHub.
pub(crate) fn on_github(remote: &str) -> Option<&str> {
    let (forge, name) = remote.split_once('/')?;
    matches!(forge, "github" | "github.com").then_some(name)
}

/// The folder of downloads of this account, where a browser first looks for a file to import.
fn downloads(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    let absolute = |name: &str| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let home = absolute(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
    if cfg!(any(windows, target_os = "macos")) {
        return Some(home.join("Downloads"));
    }
    // Its name is translated: `XDG_DOWNLOAD_DIR="$HOME/Téléchargements"`.
    let config = absolute("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
    let named = fs::read_to_string(config.join("user-dirs.dirs"))
        .ok()
        .and_then(|text| {
            let line = text
                .lines()
                .find_map(|line| line.trim().strip_prefix("XDG_DOWNLOAD_DIR="))?;
            let value = line.trim().trim_matches('"');
            match value.strip_prefix("$HOME/") {
                Some(inside) => Some(home.join(inside)),
                None => Some(PathBuf::from(value)).filter(|p| p.is_absolute()),
            }
        });
    Some(named.unwrap_or_else(|| home.join("Downloads")))
}

/// A name that is safe as a file name on every system.
fn file_name(repository: &str, rule: &str) -> String {
    let short = |text: &str| {
        let mut kept = String::new();
        for c in text.chars().take(60) {
            if c.is_ascii_alphanumeric() {
                kept.push(c.to_ascii_lowercase());
            } else if !kept.is_empty() && !kept.ends_with('-') {
                kept.push('-');
            }
        }
        kept.trim_end_matches('-').to_string()
    };
    let repo = repository.rsplit('/').next().unwrap_or_default();
    format!("spillway-{}-{}", short(repo), short(rule))
}

/// Writes a new file, numbered when the name is taken: no file of the operator is replaced.
fn write_new(folder: &Path, name: &str, text: &str) -> std::io::Result<String> {
    fs::create_dir_all(folder)?;
    let mut last = std::io::Error::from(ErrorKind::AlreadyExists);
    for number in 1..100 {
        let full = match number {
            1 => format!("{name}.json"),
            _ => format!("{name}-{number}.json"),
        };
        let opened = fs::File::options()
            .write(true)
            .create_new(true)
            .open(folder.join(&full));
        match opened {
            Ok(mut file) => return file.write_all(text.as_bytes()).map(|()| full),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => last = e,
            Err(e) => return Err(e),
        }
    }
    Err(last)
}

impl<F: Fleet> App<F> {
    /// Read on GitHub now, and kept.
    pub(crate) fn github_settings(&self, repository: &str) -> Result<Observed, CommandError> {
        let repository = deploy::full_name(repository)?;
        let settings = read(repository)?;
        let at = now();
        lock(&self.store).save_github(repository, at, &settings)?;
        Observed::new(at, settings)
    }

    /// What was last read of each repository, without asking GitHub.
    pub(crate) fn github_known(&self) -> Result<BTreeMap<String, Observed>, CommandError> {
        let known = lock(&self.store).github::<Settings>()?;
        known
            .into_iter()
            .map(|(name, saved)| Ok((name, Observed::new(saved.observed_at, saved.value)?)))
            .collect()
    }

    /// The rulesets to correct, by project, as last read.
    pub(crate) fn rules_to_fix(&self) -> Result<Vec<(String, Vec<RuleToFix>)>, CommandError> {
        let known = lock(&self.store).github::<Settings>()?;
        let projects = projects(&self.environments()?);
        Ok(projects
            .into_iter()
            .filter_map(|project| {
                let repository = project
                    .clones
                    .iter()
                    .find_map(|clone| on_github(&clone.repository.remote))?;
                let rules = known.get(repository)?.value.rules.iter();
                let to_fix = rules
                    .filter_map(|rule| {
                        let state = match rule.state {
                            State::Off => "off",
                            State::Missing => "missing",
                            State::Gap => "gap",
                            State::Ok | State::Extra => return None,
                        };
                        Some(RuleToFix {
                            name: rule.name.clone(),
                            state: state.into(),
                        })
                    })
                    .collect();
                Some((project.id, to_fix))
            })
            .collect())
    }

    /// Writes the files GitHub imports, one per ruleset, in the folder of downloads. Their names.
    pub(crate) fn github_rule_files(
        &self,
        repository: &str,
        rules: &[String],
    ) -> Result<Vec<String>, CommandError> {
        let repository = deploy::full_name(repository)?;
        let (_, wanted) = expected(&linked()?, repository)?;
        let chosen: Vec<&GithubRule> = wanted
            .rules
            .iter()
            .filter(|rule| rules.contains(&rule.name))
            .collect();
        if chosen.is_empty() || chosen.len() != rules.len() {
            return Err(CommandError::new(
                "invalid_request",
                "the project does not expect these rulesets",
            ));
        }
        let folder = downloads(|name| std::env::var_os(name))
            .ok_or_else(|| failed("cannot find the folder of downloads"))?;
        chosen
            .into_iter()
            .map(|rule| {
                let text = serde_json::to_string_pretty(&import_file(rule, &wanted.reviews))
                    .map_err(|_| CommandError::answer())?;
                write_new(&folder, &file_name(repository, &rule.name), &text)
                    .map_err(|e| failed(format!("cannot write the file to import: {e}")).into())
            })
            .collect()
    }

    /// One page of the repository on GitHub, in the browser. The view gives no address.
    pub(crate) fn github_repository_open(
        &self,
        repository: &str,
        page: RepositoryPage,
        rule: Option<u64>,
        pull: Option<u64>,
    ) -> Result<(), CommandError> {
        let repository = deploy::full_name(repository)?;
        let settings = format!("https://github.com/{repository}/settings");
        let address = match (page, rule, pull) {
            (RepositoryPage::Settings, None, None) => settings,
            (RepositoryPage::Rules, None, None) => format!("{settings}/rules"),
            (RepositoryPage::Rule, Some(number), None) => format!("{settings}/rules/{number}"),
            (RepositoryPage::Pull, None, Some(number)) => {
                format!("https://github.com/{repository}/pull/{number}")
            }
            (RepositoryPage::Access, None, None) => {
                let owner = repository.split('/').next().unwrap_or_default();
                github::installations(&linked()?)
                    .map_err(failed)?
                    .into_iter()
                    .find(|i| i.account.eq_ignore_ascii_case(owner))
                    .and_then(|i| i.settings)
                    .unwrap_or_else(|| spillway::github_app::APPS.into())
            }
            _ => {
                return Err(CommandError::new(
                    "invalid_request",
                    "a number goes with its own page only",
                ))
            }
        };
        self.fleet
            .open_url(&address)
            .map_err(|why| CommandError::new("failed", why))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_named_after_its_ruleset_and_replaces_none() {
        assert_eq!(
            file_name("octo/demo.site", "Équipe: ../../PR (main)"),
            "spillway-demo-site-quipe-pr-main"
        );
        let dir = tempfile::tempdir().unwrap();
        let write = |text| write_new(dir.path(), "a", text).unwrap();
        assert_eq!(
            (write("1"), write("2")),
            ("a.json".into(), "a-2.json".into())
        );
        assert_eq!(fs::read_to_string(dir.path().join("a.json")).unwrap(), "1");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_folder_of_downloads_follows_its_translated_name() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().to_path_buf();
        let found = || downloads(|name| (name == "HOME").then(|| home.clone().into_os_string()));
        assert_eq!(found(), Some(home.join("Downloads")));
        fs::create_dir(home.join(".config")).unwrap();
        let named = "# comment\nXDG_DOWNLOAD_DIR=\"$HOME/Téléchargements\"\n";
        fs::write(home.join(".config/user-dirs.dirs"), named).unwrap();
        assert_eq!(found(), Some(home.join("Téléchargements")));
        assert_eq!(downloads(|_| None), None);
    }

    #[test]
    fn the_fake_data_of_the_view_follows_these_types() {
        let fake = include_str!("../../spillway/ui/src/data/github.json");
        let all: BTreeMap<String, serde_json::Value> = serde_json::from_str(fake).unwrap();
        assert!(!all.is_empty());
        for (name, mut one) in all {
            let settings: Settings = serde_json::from_value(one.clone()).unwrap();
            assert!(one.as_object_mut().unwrap().remove("observed_at").is_some());
            assert_eq!(serde_json::to_value(settings).unwrap(), one, "{name}");
        }
    }

    #[test]
    fn only_a_remote_on_github_is_read() {
        assert_eq!(on_github("github/octo/demo"), Some("octo/demo"));
        assert_eq!(on_github("gitlab/octo/demo"), None);
    }
}
