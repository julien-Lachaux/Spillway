//! The deduction of a project's agents, its overlays, and the command `agents`.

use serde_json::{json, Value};
use spillway_project::catalog::{self, Item};

use crate::output::{self, Problem, Report, Severity};
use crate::paths::DEFINITION;
use crate::tree::{Entry, Tree};

const MAX_OVERLAY_BYTES: u64 = 32 * 1024;

/// Definition errors that leave nothing to deduce from. The others (a value still to be decided,
/// a command that does not exist) do not change which agents are active.
const UNUSABLE: [&str; 12] = [
    "definition_missing",
    "definition_parse_error",
    "definition_too_large",
    "definition_too_deep",
    "definition_invalid",
    "definition_ambiguous",
    "definition_outdated",
    "definition_too_new",
    "schema_version_missing",
    "schema_violation",
    "unknown_agent",
    "unknown_convention",
];

fn unusable(problem: &Problem) -> bool {
    problem.severity == Severity::Error
        && (problem.code == "io_error" || UNUSABLE.contains(&problem.code.as_str()))
}

/// What a tree's definition and overlays give. `definition` holds the problems of
/// `Tree::definition`; nothing is deduced, and nothing added, when they make it unusable.
pub struct Deduction {
    pub items: Vec<Item>,
    /// Problems of the overlays, and `agent_dependency` warnings.
    pub problems: Vec<Problem>,
}

pub fn deduce(tree: &dyn Tree, definition: &[Problem]) -> Option<Deduction> {
    if definition.iter().any(unusable) {
        return None;
    }
    let max = spillway_project::definition::MAX_BYTES as u64;
    let Ok(Entry::File(bytes)) = tree.read(DEFINITION, max) else {
        return None;
    };
    let value: Value = toml::from_str(std::str::from_utf8(&bytes).ok()?).ok()?;
    let mut items = catalog::deduce(&value);
    let mut problems: Vec<_> = catalog::dependencies(&items)
        .into_iter()
        .map(|d| {
            let mut warning =
                Problem::warning("agent_dependency", DEFINITION, format!("{}.", d.message))
                    .fix(format!("If this is not intended, {}.", d.hint));
            warning.pointer = format!("/{}/{}", d.at.0, d.at.1);
            warning
        })
        .collect();
    for item in &mut items {
        overlay(tree, item, &mut problems);
    }
    Some(Deduction { items, problems })
}

/// Check the overlay of an item, and record its path when the file is there.
fn overlay(tree: &dyn Tree, item: &mut Item, problems: &mut Vec<Problem>) {
    // A declared file that does not exist is already `file_not_found`.
    let path = item
        .overlay
        .take()
        .unwrap_or_else(|| catalog::default_overlay(item.key));
    let invalid = |message: &str| {
        Problem::error("overlay_invalid", &path, message)
            .fix("An overlay is a regular UTF-8 text file of the project, not a link.")
    };
    match tree.read(&path, MAX_OVERLAY_BYTES) {
        Ok(Entry::Missing) => return,
        Ok(Entry::NotAFile) => problems.push(invalid("not a regular file.")),
        Ok(Entry::TooLarge) => problems.push(
            Problem::error(
                "overlay_too_large",
                &path,
                format!("the overlay is larger than {MAX_OVERLAY_BYTES} bytes."),
            )
            .fix("Keep the rules the agent needs; move long texts to documentation."),
        ),
        Ok(Entry::File(bytes)) if std::str::from_utf8(&bytes).is_err() => {
            problems.push(invalid("the file is not valid UTF-8."));
        }
        Ok(Entry::File(_)) if !item.active => problems.push(
            Problem::warning(
                "overlay_unused",
                &path,
                format!("the {} {} is not active.", item.kind.as_str(), item.key),
            )
            .fix("Enable it, or delete the overlay."),
        ),
        Ok(Entry::File(_)) => {}
        Err(p) => problems.push(p),
    }
    item.overlay = Some(path);
}

fn line(item: &Item) -> String {
    let overlay = item
        .overlay
        .as_ref()
        .map(|path| format!(" (overlay: {path})"))
        .unwrap_or_default();
    output::plain(&format!(
        "{:<10}  {:<20}  {:<8}  {}{overlay}",
        item.kind.as_str(),
        item.key,
        if item.active { "active" } else { "inactive" },
        item.reason,
    ))
}

/// `agents`: print the deduction. Read-only and offline.
pub fn command(tree: &dyn Tree, version: &str, json: bool, quiet: bool) -> u8 {
    let mut problems = tree.definition();
    let found = deduce(tree, &problems);
    // Only what concerns the agents is shown: `check` reports the rest.
    if found.is_some() {
        problems.clear();
    }
    let Some(Deduction {
        items,
        problems: more,
    }) = found
    else {
        return Report::new(version.to_string(), 0, problems).print(json, quiet);
    };
    if more.iter().any(|p| p.severity == Severity::Error) {
        return Report::new(version.to_string(), 0, more).print(json, quiet);
    }
    if json {
        let mut data = json!({"version": version, "items": items});
        if !more.is_empty() {
            data["warnings"] = more.iter().map(Problem::to_json).collect();
        }
        output::out(&json!({"ok": true, "contract": output::CONTRACT, "data": data}).to_string());
    } else {
        for item in &items {
            output::out(&line(item));
        }
        for warning in &more {
            output::err(&warning.render());
        }
    }
    0
}
