//! The results for people: one line each, without colour. Every value is cleaned, so that a
//! branch or a container name cannot drive the terminal or forge a line.

use spillway_common::workspace::Workspace;
use spillway_engine::clean_text;

use super::approval::Approval;
use super::Output;

const MAX_CHARS: usize = 2000;

fn line(parts: &[&str]) -> String {
    format!("{}\n", clean_text(&parts.join("  "), MAX_CHARS))
}

/// An argument as it is, in ASCII: nothing is cut, hidden or made to look like something else,
/// since the operator approves what they read.
fn quoted(argument: &str) -> String {
    let mut text = String::from("\"");
    for c in argument.chars() {
        match c {
            '"' | '\\' => text.extend(['\\', c]),
            ' '..='~' => text.push(c),
            _ => text.extend(c.escape_unicode()),
        }
    }
    text + "\""
}

fn approval(a: &Approval) -> String {
    let heading = if a.approved {
        "approved for"
    } else {
        "NOT approved yet, commands of"
    };
    let mut text = line(&[heading, &a.project]) + &line(&["read from", &a.source]);
    for command in &a.commands {
        text += &line(&[&command.command, &command.fingerprint]);
        for (at, argument) in command.argv.iter().enumerate() {
            text += &format!("  argv[{at}]  {}\n", quoted(argument));
        }
        for file in &command.files {
            let content = file.sha256.as_deref().unwrap_or("no such file");
            text += &format!("  covers  {}  {content}\n", quoted(&file.path));
        }
        if command.files.is_empty() {
            text += "  covers no file: what this command reads in the repository may change \
                     without a new approval (list it in workspace.reads)\n";
        }
    }
    text += &line(&["fingerprint", &a.fingerprint]);
    if !a.approved {
        let workspace = a
            .workspace
            .as_deref()
            .map_or_else(String::new, |slug| format!(" --workspace {slug}"));
        let command = format!(
            "  spillway-env project approve {}{workspace} --fingerprint {} --actor operator",
            a.project, a.fingerprint
        );
        text += "Read the covered files too: approving accepts their content.\n\
                 To approve what is shown above:\n";
        text += &line(&[&command]);
    }
    text
}

fn workspace(w: &Workspace) -> String {
    let count = format!("{}/{}", w.containers.running, w.containers.total);
    let url = w.url.as_deref().unwrap_or("-");
    let mut text = line(&[&w.slug, w.state.as_str(), &count, url]);
    if let Some(error) = &w.error {
        text += &line(&["  error", &error.code, &error.message]);
    }
    for warning in &w.warnings {
        text += &line(&[
            "  warning",
            &warning.code,
            &warning.container,
            &warning.resource,
        ]);
    }
    text
}

impl Output {
    pub fn to_text(&self) -> String {
        match self {
            Self::Approval(a) => approval(a),
            Self::Workspaces { workspaces } => workspaces.iter().map(workspace).collect(),
            Self::Workspace(w) => {
                workspace(w)
                    + &line(&["  project", &w.project])
                    + &line(&["  branch", &w.branch])
                    + &line(&["  worktree", &w.worktree])
            }
            Self::Down(removal) => {
                let mut text: String = removal
                    .removed
                    .iter()
                    .map(|o| line(&["removed", o.kind, &o.name]))
                    .collect();
                text += &line(&["removed workspace", &removal.slug, "(branch kept)"]);
                text
            }
            Self::Stats { containers } => containers
                .iter()
                .map(|c| {
                    let cpu = c.cpu_percent.map_or("-".into(), |v| format!("{v} %"));
                    let memory = c.mem_bytes.map_or("-".into(), |v| format!("{v} B"));
                    let pids = c.pids.map_or("-".into(), |v| format!("{v} pids"));
                    line(&[&c.name, &c.state, &cpu, &memory, &pids])
                })
                .collect(),
            Self::Logs { lines, hook_output } => {
                let logs = lines
                    .iter()
                    .map(|l| line(&[&l.time, &l.container, &l.text]));
                let hook = hook_output.iter().map(|l| line(&["hook", l]));
                logs.chain(hook).collect()
            }
            Self::Worktrees { worktrees } => worktrees
                .iter()
                .map(|w| {
                    let kind = if w.main { "clone" } else { "worktree" };
                    let branch = w.branch.as_deref().unwrap_or("(detached)");
                    let dirty = if w.dirty { "dirty" } else { "clean" };
                    let slug = w.workspace.as_deref().unwrap_or("-");
                    line(&[&w.project, kind, branch, dirty, slug, &w.path])
                })
                .collect(),
            Self::Agent(a) => {
                let attempt = a.attempt.map_or("-".into(), |n| format!("attempt {n}"));
                line(&[
                    &a.slug,
                    a.state,
                    a.outcome.as_deref().unwrap_or("-"),
                    a.role.as_deref().unwrap_or("-"),
                    a.model.as_deref().unwrap_or("-"),
                    &attempt,
                ])
            }
            Self::Definition(d) => {
                let mut text = line(&[&d.project, &d.base, &d.commit]);
                for overlay in &d.overlays {
                    text += &line(&[overlay.key, &overlay.path]);
                }
                for path in &d.omitted {
                    text += &line(&["omitted", path]);
                }
                text
            }
            // The input of `runq declare`, to be sent as it is.
            Self::RunSettings(s) => s.input.clone(),
            Self::Tests(t) => {
                let mut text = line(&[&t.slug, t.state, t.outcome.as_deref().unwrap_or("-")]);
                for l in &t.lines {
                    text += &line(&[l]);
                }
                text
            }
            Self::Refs(r) => {
                let branches = r
                    .branches
                    .iter()
                    .map(|b| line(&["branch", &b.commit, &b.name]));
                let requests = r
                    .pull_requests
                    .iter()
                    .map(|p| line(&["pull request", &p.commit, &p.number.to_string()]));
                branches.chain(requests).collect()
            }
            Self::Rule(r) => {
                let mut text = line(&[&r.id, r.state, r.outcome.as_deref().unwrap_or("-")]);
                for l in &r.lines {
                    text += &line(&[l]);
                }
                text
            }
            Self::AgentLogs { lines } => lines.iter().map(|l| line(&[l])).collect(),
            Self::Changes(c) => {
                let clean = if c.clean { "clean" } else { "dirty" };
                let count = |n: Option<u64>| n.map_or("-".into(), |n| n.to_string());
                let mut text = line(&[&c.slug, &c.commit, clean]);
                for f in &c.files {
                    text += &line(&[&count(f.added), &count(f.removed), &f.path]);
                }
                text
            }
            Self::Providers { providers } => providers
                .iter()
                .map(|p| {
                    let configured = if p.configured {
                        "configured"
                    } else {
                        "not configured"
                    };
                    let responds = match p.responds {
                        Some(true) => "responds",
                        Some(false) => "does not respond",
                        None => "not tested",
                    };
                    line(&[&p.provider, configured, responds])
                })
                .collect(),
            Self::WorktreeRemoved { path } => line(&["removed worktree", path]),
            Self::Routes { routes } | Self::RouteRemoved { removed: routes } => {
                let verb = match self {
                    Self::RouteRemoved { .. } => "removed",
                    _ => "route",
                };
                routes
                    .iter()
                    .map(|r| {
                        let url = r.url.as_deref().unwrap_or("-");
                        let slug = r.workspace.as_deref().unwrap_or("(orphan)");
                        let status = r.status.map_or(String::new(), |s| s.to_string());
                        line(&[verb, url, slug, &status])
                    })
                    .collect()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_argument_to_approve_is_shown_whole_and_in_ascii() {
        assert_eq!(quoted("a b"), "\"a b\"");
        assert_eq!(
            quoted("\u{1b}[2J\n\u{202e}\"\\"),
            "\"\\u{1b}[2J\\u{a}\\u{202e}\\\"\\\\\""
        );
        assert_eq!(quoted(&"x".repeat(4000)).len(), 4002);
    }
}
