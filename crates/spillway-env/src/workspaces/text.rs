//! The results for people: one line each, without colour. Every value is cleaned, so that a
//! branch or a container name cannot drive the terminal or forge a line.

use spillway_common::workspace::Workspace;
use spillway_engine::clean_text;

use super::Output;

const MAX_CHARS: usize = 2000;

fn line(parts: &[&str]) -> String {
    format!("{}\n", clean_text(&parts.join("  "), MAX_CHARS))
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
