//! `project.run-settings`: how a runner prepares the runs of a project, from the `runs` section of
//! its definition at the base branch, in the form `runq declare` reads (`specs/spec-runq.md`). The
//! name of the project on the runner is also given to `runq-remote`, in the clone's configuration.
//! `workspace up` does both: it names the project and sends its settings to the runner.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io::Write;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde::Serialize;
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_engine::clean_text;

use super::exec::{self, Spec};
use super::git::Git;
use super::project::{self, Project, Runs};
use super::{declared, tests_run, Context, Output};
use crate::repo::url;
use crate::{runs, settings};

const MAX_TEMPLATE_BYTES: u64 = 64 * 1024;
/// Where `runq-remote` reads the name of the project.
const PROJECT_KEY: &str = "runq.project";
/// The stored value: `remote get-url` would apply the rewrites of the configuration.
const ORIGIN_KEY: &str = "remote.origin.url";
/// A runner that does not answer delays a workspace by this much, no more.
const DECLARE_LIMIT: Duration = Duration::from_secs(20);

#[derive(Debug, Serialize)]
pub struct RunSettings {
    pub project: String,
    /// Name of the project on the runner.
    pub runner_project: String,
    /// The repository the runner keeps this name for, when the clone has a usable `origin`.
    pub repository: Option<String>,
    pub base: String,
    pub commit: String,
    pub prepare: Vec<String>,
    pub env: BTreeMap<String, String>,
    /// Path of the `.env` template, and its content.
    pub env_template: Option<Template>,
    /// What `runq declare <runner_project>` reads on its input.
    pub input: String,
}

#[derive(Debug, Serialize)]
pub struct Template {
    pub path: String,
    pub content: String,
}

pub async fn show(
    context: &Context<'_>,
    reference: &str,
    base: Option<&str>,
) -> Result<Output, ContractError> {
    let project = project::resolve(&context.root, reference)?;
    let git = Git::new(context.machine)?;
    let base = declared::base_branch(&git, &project.repo, base).await?;
    let (commit, declared) = declared_runs(&git, &project, &base).await?;
    let runner_project = runner_name(context, &project, &declared)?;
    let env_template = template(&git, &project, &commit, &declared).await?;
    let repository = repository(&git, &project).await?;
    Ok(Output::RunSettings(Box::new(RunSettings {
        input: input(repository.as_deref(), &declared, env_template.as_ref()),
        project: project.id,
        runner_project,
        repository,
        base,
        commit,
        prepare: declared.prepare,
        env: declared.env,
        env_template,
    })))
}

/// Which repository this is, for the runner to tell apart two projects with the same name.
async fn repository(git: &Git<'_>, project: &Project) -> Result<Option<String>, ContractError> {
    let origin = git.config(&project.repo, ORIGIN_KEY).await?;
    Ok(origin.as_deref().and_then(url::identity))
}

async fn template(
    git: &Git<'_>,
    project: &Project,
    commit: &str,
    declared: &Runs,
) -> Result<Option<Template>, ContractError> {
    let Some(path) = declared.env_template.clone() else {
        return Ok(None);
    };
    let content = git
        .file_at(&project.repo, commit, &path, MAX_TEMPLATE_BYTES)
        .await?
        .flatten()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or_else(|| {
            ContractError::invalid(format!(
                "runs.env_template: {path} is not a text file of at most 64 KiB at the base branch"
            ))
        })?;
    Ok(Some(Template { path, content }))
}

/// What the runner is to know about a project.
pub struct Declaration {
    /// Name of the project on the runner.
    name: String,
    input: String,
}

/// Give `runq-remote` the name of the project on the runner of this environment, and read the
/// settings to send there. A name already there is only replaced by the one the definition
/// declares. A failure does not stop the workspace: its runs alone need it.
pub async fn name_on_runner(
    context: &Context<'_>,
    git: &Git<'_>,
    project: &Project,
) -> Option<Declaration> {
    context.settings.get(settings::RUNNER)?;
    let named = async {
        let base = declared::base_branch(git, &project.repo, None).await?;
        let (commit, declared) = declared_runs(git, project, &base).await?;
        let name = set_name(context, git, project, &declared).await?;
        Ok::<_, ContractError>((commit, declared, name))
    };
    let (commit, declared, name) = match named.await {
        Ok(named) => named,
        Err(error) => {
            context.events.warning(
                "runner_project_unnamed",
                &format!(
                    "the project has no name on the runner, its runs are refused: {}",
                    error.message
                ),
            );
            return None;
        }
    };
    let input = async {
        let template = template(git, project, &commit, &declared).await?;
        let repository = repository(git, project).await?;
        Ok::<_, ContractError>(input(repository.as_deref(), &declared, template.as_ref()))
    };
    match input.await {
        Ok(input) => Some(Declaration { name, input }),
        Err(error) => {
            undeclared(context, &error.message);
            None
        }
    }
}

fn undeclared(context: &Context<'_>, why: &str) {
    context.events.warning(
        "runner_project_undeclared",
        &format!(
            "the settings of the project's runs did not reach the runner, which keeps those it \
             has, if any: {why}"
        ),
    );
}

/// Send the settings to the runner through `runq-remote`, which creates the project there if it is
/// new. They are sent at each `up`: the runner may have been installed again, and they may have
/// changed. As for the name, a failure is a warning.
pub async fn declare(context: &Context<'_>, repo: &Path, declaration: &Declaration) {
    if let Err(why) = send(context, repo, declaration).await {
        undeclared(context, &why);
    }
}

async fn send(context: &Context<'_>, repo: &Path, declaration: &Declaration) -> Result<(), String> {
    let program = tests_run::program(context.machine)
        .ok_or("runq-remote is not installed on this environment")?;
    let (reader, mut writer) = std::io::pipe().map_err(|e| e.to_string())?;
    let input = declaration.input.clone();
    // Ends with the program at the latest: nothing reads the pipe any more.
    std::thread::spawn(move || writer.write_all(input.as_bytes()));
    let spec = Spec {
        program: &program,
        args: &["declare", &declaration.name].map(OsStr::new),
        cwd: repo,
        env: &[],
        limit: DECLARE_LIMIT,
    };
    let mut last = String::new();
    let code = exec::stream_from(context.machine, &spec, Stdio::from(reader), &mut |line| {
        if !line.trim().is_empty() {
            last = clean_text(line, 300);
        }
    })
    .await?;
    match code {
        Some(0) => Ok(()),
        _ if last.is_empty() => Err("runq-remote failed".into()),
        _ => Err(last),
    }
}

/// The name given to `runq-remote`.
async fn set_name(
    context: &Context<'_>,
    git: &Git<'_>,
    project: &Project,
    declared: &Runs,
) -> Result<String, ContractError> {
    let current = git.config(&project.repo, PROJECT_KEY).await?;
    if let (Some(current), None) = (&current, &declared.project_name) {
        return Ok(current.clone());
    }
    let name = runner_name(context, project, declared)?;
    if current.as_deref() != Some(&name) {
        git.set_config(&project.repo, PROJECT_KEY, &name).await?;
    }
    Ok(name)
}

async fn declared_runs(
    git: &Git<'_>,
    project: &Project,
    base: &str,
) -> Result<(String, Runs), ContractError> {
    let commit = declared::base_commit(git, &project.repo, base).await?;
    let runs = match declared::definition_text(git, &project.repo, &commit).await? {
        Some(text) => project::runs(&text)?,
        None => Runs::default(),
    };
    Ok((commit, runs))
}

/// The declared name, else the project's own, when the run queue accepts it. Not its own when
/// another project here has it: they would share a repository, a folder and settings there.
fn runner_name(
    context: &Context<'_>,
    project: &Project,
    declared: &Runs,
) -> Result<String, ContractError> {
    if declared.project_name.is_none() {
        let other = project::all(&context.root)
            .into_iter()
            .find(|p| p.name == project.name && p.id != project.id);
        if let Some(other) = other {
            return Err(ContractError::new(
                ErrorCode::NotConfigured,
                format!(
                    "{} has the same name and would share its place on the runner: declare \
                     runs.project_name",
                    other.id
                ),
            ));
        }
    }
    let name = declared.project_name.as_deref().unwrap_or(&project.name);
    if runs::valid_project(name) {
        return Ok(name.to_string());
    }
    Err(ContractError::new(
        ErrorCode::NotConfigured,
        "the run queue takes lowercase letters, digits, _ and - (64 at most) for the name of a \
         project: declare runs.project_name",
    ))
}

/// One line per value, in base64: no shell ever reads them.
fn input(repository: Option<&str>, declared: &Runs, dotenv: Option<&Template>) -> String {
    let mut lines = String::new();
    let mut add = |kind: char, value: &str| {
        lines.push(kind);
        lines.push(' ');
        lines.push_str(&base64(value.as_bytes()));
        lines.push('\n');
    };
    if let Some(repository) = repository {
        add('R', repository);
    }
    for (name, value) in &declared.env {
        add('E', &format!("{name}={value}"));
    }
    for argument in &declared.prepare {
        add('P', argument);
    }
    if let Some(template) = dotenv {
        add('T', &template.content);
    }
    lines + "GO\n"
}

fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = chunk
            .iter()
            .fold(0u32, |group, b| group << 8 | u32::from(*b))
            << (8 * (3 - chunk.len()));
        for place in 0..4 {
            text.push(if place <= chunk.len() {
                char::from(DIGITS[(group >> (18 - 6 * place)) as usize & 63])
            } else {
                '='
            });
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_of_every_length() {
        for (text, encoded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("\u{ff}\u{3fe}~?", "w7/Pvn4/"),
        ] {
            assert_eq!(base64(text.as_bytes()), encoded, "{text}");
        }
    }

    #[test]
    fn the_settings_are_read_from_the_definition() {
        let text = "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"demo\"\n";
        assert_eq!(project::runs(text).unwrap(), Runs::default());
        let all = format!(
            "{text}[runs]\nproject_name = \"site\"\nprepare = [\"npm\", \"ci\"]\n\
             env_template = \".env.test\"\nenv = {{ TZ = \"UTC\", A = \"b c\" }}\n"
        );
        let runs = project::runs(&all).unwrap();
        assert_eq!(runs.project_name.as_deref(), Some("site"));
        assert_eq!(
            input(Some("a.b/c"), &runs, None),
            "R YS5iL2M=\nE QT1iIGM=\nE VFo9VVRD\nP bnBt\nP Y2k=\nGO\n"
        );
        let undecided = format!("{text}[runs]\nprepare = \"to-be-decided\"\n");
        assert!(project::runs(&undecided)
            .unwrap_err()
            .message
            .contains("to be decided"));
    }
}
