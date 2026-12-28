//! Final-level checks the JSON Schema cannot express. They read, and never run, what the
//! definition declares.

use serde_json::Value;

use super::env_file::EnvFile;
use super::files::FileStatus;
use super::Catalog;
use super::{secrets, Context, Problem, Report, Severity, MAX_BYTES, TO_BE_DECIDED};

/// Every field holding a command, and where that command runs.
const COMMANDS: [(&[&str], &str); 5] = [
    (&["workspace", "up"], "environment"),
    (&["workspace", "down"], "environment"),
    (&["tests", "unit", "command"], "container"),
    (&["tests", "e2e", "command"], "container"),
    (&["runs", "prepare"], "container"),
];

/// Keys of `agents` that are settings, not agents of the catalog.
const AGENT_SETTINGS: [&str; 3] = ["isolation", "image", "roles"];

/// The tree may be schema-invalid: every check skips what does not have the expected type.
pub(super) fn check(tree: &Value, context: &Context<'_>, report: &mut Report<'_>) {
    undecided(tree, &mut Vec::new(), report);
    open_questions(tree, report);
    project_name(tree, report);
    for (path, place) in COMMANDS {
        command(tree, path, place, context, report);
    }
    for map in ["agents", "conventions"] {
        toggles(tree, map, context, report);
    }
    isolation(tree, context, report);
    workspace_containers(tree, report);
    env_file(tree, report);
    secrets::check_tree(tree, report);
    env_template(tree, context, report);
    test_image(tree, report);
}

fn owned(path: &[&str]) -> Vec<String> {
    path.iter().map(|s| s.to_string()).collect()
}

fn undecided(value: &Value, path: &mut Vec<String>, report: &mut Report<'_>) {
    match value {
        Value::String(text) if text == TO_BE_DECIDED => report.error(
            path,
            "definition_undecided",
            "still \"to-be-decided\"",
            "replace it with the decided value, or remove the optional field",
        ),
        _ => each_child(value, path, |child, path| undecided(child, path, report)),
    }
}

/// Visit the items of a list or the values of a table, with `path` pointing to each.
pub(super) fn each_child(
    value: &Value,
    path: &mut Vec<String>,
    mut visit: impl FnMut(&Value, &mut Vec<String>),
) {
    let mut at = |name: String, child: &Value| {
        path.push(name);
        visit(child, path);
        path.pop();
    };
    match value {
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                at(index.to_string(), item);
            }
        }
        Value::Object(map) => {
            for (key, item) in map {
                at(key.clone(), item);
            }
        }
        _ => {}
    }
}

fn open_questions(tree: &Value, report: &mut Report<'_>) {
    let count = tree["open_questions"].as_array().map_or(0, Vec::len);
    if count > 0 {
        report.error(
            &owned(&["open_questions"]),
            "open_questions_pending",
            &format!("questions still open: {count}"),
            "answer each question in the field it blocks, then remove its entry",
        );
    }
}

fn project_name(tree: &Value, report: &mut Report<'_>) {
    let project = &tree["project"];
    let (Some(name), Some(remote)) = (project["name"].as_str(), project["remote"].as_str()) else {
        return;
    };
    // Without a slash the remote is malformed, which the schema reports.
    if remote
        .rsplit_once('/')
        .is_some_and(|(_, last)| last != name)
    {
        report.error(
            &owned(&["project", "remote"]),
            "project_name_mismatch",
            "the last segment of the remote is not the project name",
            "project.name is the repository name: make both equal",
        );
    }
}

fn command(
    tree: &Value,
    path: &[&str],
    place: &str,
    context: &Context<'_>,
    report: &mut Report<'_>,
) {
    let value = path.iter().fold(tree, |node, key| &node[*key]);
    let Some(program) = value[0].as_str() else {
        return;
    };
    if program.is_empty() || program == TO_BE_DECIDED {
        return; // Reported by another check.
    }
    let mut at = owned(path);
    at.push("0".into());
    if !program.contains('/') {
        return report.warning(
            &at,
            "command_unverified",
            &format!("the program is a name looked up in PATH: it cannot be checked outside the {place} it runs in"),
            &format!("make sure the {place} provides it"),
        );
    }
    let Some(file) = repository_path(program) else {
        return report.error(
            &at,
            "command_not_found",
            "the program is a path outside the repository",
            "use a name looked up in PATH, or a path relative to the repository root without \"..\"",
        );
    };
    let hint = "commit the script, or correct its path (relative to the repository root)";
    match context.files.map(|files| files.status(&file)) {
        Some(FileStatus::Tracked) => {}
        Some(FileStatus::Missing) => report.error(
            &at,
            "command_not_found",
            "the program is not a file of the repository",
            hint,
        ),
        Some(FileStatus::Untracked) => report.error(
            &at,
            "command_not_found",
            "the program exists but Git does not track it",
            hint,
        ),
        Some(FileStatus::Unknown) | None => report.warning(
            &at,
            "command_unverified",
            "could not check that Git tracks the program",
            hint,
        ),
    }
}

/// A program path without its `./` segments, or `None` if it can leave the repository.
fn repository_path(program: &str) -> Option<String> {
    if program.starts_with('/') || program.split('/').any(|part| part == "..") {
        return None;
    }
    let parts: Vec<&str> = program
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn toggles(tree: &Value, map: &str, context: &Context<'_>, report: &mut Report<'_>) {
    let Some(entries) = tree[map].as_object() else {
        return;
    };
    for (key, entry) in entries {
        if map == "agents" && AGENT_SETTINGS.contains(&key.as_str()) {
            continue;
        }
        let mut path = vec![map.to_string(), key.clone()];
        if let Some(catalog) = context.catalog {
            catalogue_key(catalog, map, key, report);
        }
        path.push("overlay".into());
        referenced_file(&entry["overlay"], &path, context, report);
    }
}

fn isolation(tree: &Value, context: &Context<'_>, report: &mut Report<'_>) {
    let agents = &tree["agents"];
    let roles = agents["roles"].as_object();
    if agents["isolation"] == "container"
        && agents.get("image").is_none()
        && roles.is_none_or(|roles| roles.is_empty())
    {
        report.error(
            &owned(&["agents", "image"]),
            "agent_image_missing",
            "agents run in containers, but no image is declared",
            "declare agents.image, or one image per role in agents.roles",
        );
    }
    if agents["isolation"] == "sandbox" {
        let unused = |at: &[&str], report: &mut Report<'_>| {
            report.warning(
                &owned(at),
                "agent_image_unused",
                "agents in a sandbox run the programs of the environment, not an image",
                "remove it, or set agents.isolation to \"container\"",
            );
        };
        if agents.get("image").is_some() {
            unused(&["agents", "image"], report);
        }
        for role in roles.into_iter().flatten().map(|(role, _)| role) {
            unused(&["agents", "roles", role, "image"], report);
        }
    }
    let (Some(catalog), Some(roles)) = (context.catalog, roles) else {
        return;
    };
    for role in roles.keys() {
        catalogue_role(catalog, role, report);
    }
}

/// The containers of an isolated project: one serves the URL, and nothing else starts them.
fn workspace_containers(tree: &Value, report: &mut Report<'_>) {
    let workspace = &tree["workspace"];
    let isolated = tree["agents"]["isolation"]
        .as_str()
        .is_some_and(|mode| mode != "standard");
    if let Some(containers) = workspace["containers"].as_object() {
        let at = owned(&["workspace", "containers"]);
        let serving = containers.values().filter(|c| c.get("port").is_some());
        if serving.count() != 1 {
            report.error(
                &at,
                "workspace_port",
                "exactly one container serves the workspace's URL",
                "declare port on that container, and on no other",
            );
        }
        if !isolated {
            report.warning(
                &at,
                "workspace_containers_unused",
                "these containers are only created when agents are isolated",
                "set agents.isolation to \"sandbox\" or \"container\", or use workspace.up",
            );
        }
    } else if isolated && workspace.get("up").is_some() {
        report.warning(
            &owned(&["workspace", "up"]),
            "workspace_up_unused",
            "agents are isolated, so this command does not run on the environment",
            "declare the application in workspace.containers",
        );
    }
}

fn env_file(tree: &Value, report: &mut Report<'_>) {
    let workspace = &tree["workspace"];
    let Ok(file) = serde_json::from_value::<EnvFile>(workspace["env_file"].clone()) else {
        return; // Absent, or reported by the schema.
    };
    let words = |key: &str| -> Vec<String> {
        let items = workspace[key].as_array().into_iter().flatten();
        items
            .filter_map(|i| i.as_str().map(str::to_string))
            .collect()
    };
    let reads = words("reads");
    if file.is_covered(&words("up"), &reads) || file.is_covered(&words("down"), &reads) {
        report.error(
            &owned(&["workspace", "env_file", "path"]),
            "env_file_covered",
            "the approval of workspace.up or workspace.down would cover this file, which differs in each workspace",
            "take it out of the command's arguments and of workspace.reads",
        );
    }
}

/// An entry of `agents` or `conventions` that the catalogue does not have.
fn catalogue_key(catalog: &Catalog, map: &str, key: &str, report: &mut Report<'_>) {
    let (known, code) = match map {
        "agents" => (&catalog.agents, "unknown_agent"),
        _ => (&catalog.conventions, "unknown_convention"),
    };
    if !known.iter().any(|k| k == key) {
        report.error(
            &owned(&[map, key]),
            code,
            "the installed catalog does not have this key",
            &format!("remove it, or use one of: {}", known.join(", ")),
        );
    }
}

/// An entry of `agents.roles` that is not an agent of the catalogue.
fn catalogue_role(catalog: &Catalog, role: &str, report: &mut Report<'_>) {
    if !catalog.agents.iter().any(|k| k == role) {
        report.error(
            &owned(&["agents", "roles", role]),
            "unknown_agent",
            "the installed catalog does not have this role",
            &format!("remove it, or use one of: {}", catalog.agents.join(", ")),
        );
    }
}

/// The catalogue checks alone, for a draft: the other checks of [`check`] wait for the final level.
pub(super) fn catalogue_keys(tree: &Value, catalog: &Catalog, report: &mut Report<'_>) {
    for map in ["agents", "conventions"] {
        for key in tree[map].as_object().into_iter().flatten().map(|(k, _)| k) {
            if map != "agents" || !AGENT_SETTINGS.contains(&key.as_str()) {
                catalogue_key(catalog, map, key, report);
            }
        }
    }
    let roles = tree["agents"]["roles"].as_object().into_iter().flatten();
    for (role, _) in roles {
        catalogue_role(catalog, role, report);
    }
}

/// Report a missing file; returns its path when it is there.
fn referenced_file<'v>(
    value: &'v Value,
    path: &[String],
    context: &Context<'_>,
    report: &mut Report<'_>,
) -> Option<&'v str> {
    let (file, files) = (value.as_str()?, context.files?);
    if file == TO_BE_DECIDED {
        return None;
    }
    let present = repository_path(file).is_some_and(|f| files.status(&f) != FileStatus::Missing);
    if !present {
        report.error(
            path,
            "file_not_found",
            "the file does not exist in the repository",
            "create it, or correct the path (relative to the repository root)",
        );
    }
    present.then_some(file)
}

/// End-to-end tests without the image a runner needs for them. A warning: a project that never
/// uses a runner does not need it.
fn test_image(tree: &Value, report: &mut Report<'_>) {
    if tree["tests"]["e2e"].is_object() && tree["runs"].get("image").is_none() {
        report.warning(
            &owned(&["runs", "image"]),
            "e2e_image_missing",
            "end-to-end tests are declared without the image of their run: a runner refuses them",
            "declare runs.image, pinned by digest, if a runner runs these tests",
        );
    }
}

fn env_template(tree: &Value, context: &Context<'_>, report: &mut Report<'_>) {
    let path = owned(&["runs", "env_template"]);
    let value = &tree["runs"]["env_template"];
    let Some(file) = referenced_file(value, &path, context, report) else {
        return;
    };
    let Some(bytes) = context.files.and_then(|files| files.read(file, MAX_BYTES)) else {
        return;
    };
    for (line, message) in secrets::check_env_file(&String::from_utf8_lossy(&bytes)) {
        if !report.count(Severity::Warning) {
            continue;
        }
        report.problems.push(Problem {
            severity: Severity::Warning,
            code: "secret_suspected".into(),
            file: file.to_string(),
            line: Some(line),
            pointer: super::pointer(&path),
            message: super::render::printable(&format!("in the template, line {line}: {message}")),
            hint: secrets::HINT.into(),
        });
    }
}
