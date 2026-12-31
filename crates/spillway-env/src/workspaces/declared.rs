//! `project.definition`: the project definition, its agent overlays and the Spillway version it
//! pins, as they are at the base branch. Only those files, read from Git's objects: no path is taken from the caller, and no
//! link is followed.

use std::path::Path;

use serde::Serialize;
use spillway_common::envelope::ContractError;
use spillway_project::catalog;
use spillway_project::definition::{DEFINITION_PATH, MAX_BYTES, RULES_PATH};

use super::git::Git;
use super::{internal, project, Context, Output};

pub(super) const MAX_OVERLAY_BYTES: u64 = 32 * 1024;
const LOCK_PATH: &str = ".spillway/lock.toml";
const MAX_LOCK_BYTES: u64 = 1 << 20;
/// Longest version given to a caller.
const MAX_VERSION_CHARS: usize = 64;
/// Where overlays are read from, whatever the definition declares.
const OVERLAY_FOLDER: &str = ".spillway/";

#[derive(Debug, Serialize)]
pub struct ProjectDefinition {
    pub project: String,
    /// The branch that was read, and its commit.
    pub base: String,
    pub commit: String,
    /// `.spillway/project.toml`; `null` when the branch has none.
    pub definition: Option<String>,
    pub overlays: Vec<Overlay>,
    /// `.spillway/rules.toml`; `null` when the branch has none, or one that is not given.
    pub rules: Option<String>,
    /// Declared or default overlays, and the rules, that are there but not given: outside `.spillway/`, too
    /// large, or not plain text files.
    pub omitted: Vec<String>,
    /// `.spillway/lock.toml`; `null` when the branch has none.
    pub lock: Option<Lock>,
}

#[derive(Debug, Serialize)]
pub struct Lock {
    /// The Spillway version the project pins; `null` when the file does not give one.
    pub version: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Overlay {
    pub key: &'static str,
    pub path: String,
    pub content: String,
}

/// The branch asked for, else the one new branches start from.
pub async fn base_branch(
    git: &Git<'_>,
    repo: &Path,
    base: Option<&str>,
) -> Result<String, ContractError> {
    if let Some(base) = base {
        return Ok(base.to_string());
    }
    let start = git.default_start(repo).await?;
    let name = start.strip_prefix("refs/remotes/origin/").unwrap_or(&start);
    Ok(name.to_string())
}

/// The commit of `base` as the forge has it, else as the clone has it.
pub async fn base_commit(git: &Git<'_>, repo: &Path, base: &str) -> Result<String, ContractError> {
    let remote = format!("refs/remotes/origin/{base}");
    if git.has_ref(repo, &remote).await.unwrap_or(false) {
        git.commit_of(repo, &remote).await
    } else {
        git.commit_of(repo, base).await
    }
}

/// The definition file of a commit, if it has one.
pub async fn definition_text(
    git: &Git<'_>,
    repo: &Path,
    commit: &str,
) -> Result<Option<String>, ContractError> {
    match git
        .file_at(repo, commit, DEFINITION_PATH, MAX_BYTES as u64)
        .await?
    {
        None => Ok(None),
        Some(bytes) => bytes
            .and_then(|b| String::from_utf8(b).ok())
            .map(Some)
            .ok_or_else(|| internal("the project definition is not a text file of at most 64 KiB")),
    }
}

/// The rules file of a commit, if it has one. `Some(None)`: not a text file of the right size.
pub async fn rules_text(
    git: &Git<'_>,
    repo: &Path,
    commit: &str,
) -> Result<Option<Option<String>>, ContractError> {
    let found = git
        .file_at(repo, commit, RULES_PATH, MAX_BYTES as u64)
        .await?;
    Ok(found.map(|bytes| bytes.and_then(|b| String::from_utf8(b).ok())))
}

/// The lock of a commit, if it has one. `version` is readable in every lock format.
async fn lock_of(git: &Git<'_>, repo: &Path, commit: &str) -> Result<Option<Lock>, ContractError> {
    let found = git.file_at(repo, commit, LOCK_PATH, MAX_LOCK_BYTES).await?;
    Ok(found.map(|bytes| Lock {
        version: bytes
            .and_then(|b| String::from_utf8(b).ok())
            .and_then(|text| text.parse::<toml::Table>().ok())
            .and_then(|lock| semver::Version::parse(lock.get("version")?.as_str()?).ok())
            .map(|version| version.to_string())
            .filter(|version| version.len() <= MAX_VERSION_CHARS),
    }))
}

pub async fn run(
    context: &Context<'_>,
    reference: &str,
    base: Option<&str>,
    fetch: bool,
) -> Result<Output, ContractError> {
    let project = project::resolve(&context.root, reference)?;
    let git = Git::new(context.machine)?;
    if fetch && !git.fetch(&project.repo).await? {
        return Err(super::runtime("the clone cannot be fetched"));
    }
    let base = base_branch(&git, &project.repo, base).await?;
    let commit = base_commit(&git, &project.repo, &base).await?;
    let definition = definition_text(&git, &project.repo, &commit).await?;
    let declared: toml::Table = definition
        .as_deref()
        .and_then(|text| text.parse().ok())
        .unwrap_or_default();
    let value = serde_json::to_value(declared).map_err(|e| internal(e.to_string()))?;
    let (mut overlays, mut omitted) = (Vec::new(), Vec::new());
    for item in catalog::deduce(&value) {
        let path = item
            .overlay
            .unwrap_or_else(|| catalog::default_overlay(item.key));
        let plain = path.starts_with(OVERLAY_FOLDER)
            && path.split('/').all(|p| !matches!(p, "" | "." | ".."))
            && !path.contains(char::is_control);
        if !plain {
            omitted.push(path);
            continue;
        }
        let found = git
            .file_at(&project.repo, &commit, &path, MAX_OVERLAY_BYTES)
            .await?;
        match found.map(|bytes| bytes.and_then(|b| String::from_utf8(b).ok())) {
            None => {}
            Some(Some(content)) => overlays.push(Overlay {
                key: item.key,
                path,
                content,
            }),
            Some(None) => omitted.push(path),
        }
    }
    let rules = rules_text(&git, &project.repo, &commit).await?;
    if rules == Some(None) {
        omitted.push(RULES_PATH.into());
    }
    let lock = lock_of(&git, &project.repo, &commit).await?;
    Ok(Output::Definition(Box::new(ProjectDefinition {
        project: project.id,
        base,
        commit,
        definition,
        overlays,
        rules: rules.flatten(),
        omitted,
        lock,
    })))
}
