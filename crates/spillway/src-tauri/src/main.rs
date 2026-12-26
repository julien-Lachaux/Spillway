//! The desktop application: one window showing the view, and the commands of
//! `spillway-ui-commands`. Everything the commands do is in that crate; nothing is decided here.

// No console window on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;
use std::sync::Arc;

use serde_json::{json, Value};
use spillway_ui_commands::{App, CommandError};
use tauri::webview::NewWindowResponse;
use tauri::{Manager, State, Url, WebviewUrl, WebviewWindowBuilder};

/// The one `App`, or why it could not be opened: every command then answers with that.
struct Core(Result<Arc<App>, CommandError>);

impl Core {
    /// A command blocks while environments are asked: it runs off the threads of the interface.
    async fn run(&self, command: &'static str, args: Value) -> Result<Value, CommandError> {
        let app = self.0.clone()?;
        tauri::async_runtime::spawn_blocking(move || app.dispatch(command, args))
            .await
            .map_err(|e| CommandError::new("internal", e.to_string()))?
    }
}

/// One Tauri command per command of the core, under the same names.
macro_rules! commands {
    ($($name:ident($($arg:ident: $type:ty),*);)*) => {
        $(
            // One argument per field the view sends.
            #[allow(clippy::too_many_arguments)]
            #[tauri::command(rename_all = "snake_case")]
            async fn $name(
                core: State<'_, Core>,
                $($arg: $type),*
            ) -> Result<Value, CommandError> {
                core.run(stringify!($name), json!({ $((stringify!($arg)): $arg),* })).await
            }
        )*

        fn handler() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
            tauri::generate_handler![$($name),*]
        }
    };
}

commands! {
    list_environments();
    attention();
    notices();
    projects();
    orchestrators();
    tasks();
    activity();
    journal();
    configuration();
    save_configuration(shortcuts_enabled: Option<bool>, thresholds: Option<Value>, environment_thresholds: Option<Value>, shortcuts: Option<Value>, welcome: Option<Value>, defaults: Option<Value>, ssh_agent: Option<bool>);
    workspace_up(environment: String, project: String, branch: String, base: Option<String>);
    workspace_down(environment: String, slug: String);
    workspace_open(environment: String, slug: String);
    worktree_remove(environment: String, path: String);
    route_remove(environment: String, address: String);
    route_probe(environment: String, host: String);
    environment_remove(environment: String);
    check_environment(environment: String);
    task_stop(orchestrator: String, task: String);
    task_retry(orchestrator: String, task: String);
    task_approve(orchestrator: String, task: String);
    task_create(orchestrator: String, project: String, title: String, task_type: String, instructions: String, level: u32, agent: String, language: Option<String>, environment: Option<String>, card: Option<Value>);
    project_move(project: String, from: String, to: String);
    project_stop(orchestrator: String, project: String, stop_tasks: bool);
    project_start(orchestrator: String, project: String);
    provider_test(provider: Option<String>);
    mark_read(ids: Vec<String>, read: Option<bool>);
    history(environment: String, from: String, to: String, step: u64);
    list_runs(environment: String);
    list_worktrees(environment: String);
    list_routes(environment: String);
    containers(environment: String, slug: String);
    logs(environment: String, slug: String);
    environment_probe(name: String, address: String);
    environment_add(name: String, address: String, fingerprint: String);
    environment_roles(environment: String, roles: Vec<String>);
    github_status();
    github_app();
    github_app_save(client_id: String);
    github_app_open();
    github_link_start();
    github_link_poll();
    deployments();
    project_check(check: String, environment: String, repository: Option<String>, owner: Option<String>, name: Option<String>);
    project_tool_install();
    github_owners();
    github_page(page: String, repository: Option<String>);
    github_trust();
    workstation_key();
    project_create(environment: String, name: String, owner: Option<String>, public: bool);
    project_deploy(environment: String, repository: String);
    project_step(environment: String, repository: String);
    project_abandon(environment: String, repository: String);
    github_unlink();
    github_repositories(page: u32);
    key_check(environment: String, project: String);
    environment_limit(environment: String, key: String, value: u32);
    environment_runner(environment: String, runner: Option<String>);
    identity_status(environment: String);
    identity_setup(environment: String, github: String, gitlab: String);
    rules();
    rule_runs(orchestrator: String, project: String, rule: String);
    rule_enable(orchestrator: String, project: String, rule: String, environment: String, enabled: bool, passphrase: Option<String>);
    project_agents(environment: String, project: String);
    latest_release();
    environment_update(environment: String, version: String);
    model_matrix();
    approvals();
    approve(commands: Vec<Value>, passphrase: Option<String>);
    task_lower_level(orchestrator: String, task: String, level: u32);
    groups();
    group_save(name: String, description: String, context: Option<String>, create: bool);
    group_sync(environment: String, group: String, context: String);
}

/// Whether the window may go to `url`: the embedded view only, never a remote page.
fn own_page(url: &Url) -> bool {
    let (scheme, host) = if cfg!(windows) {
        ("http", "tauri.localhost")
    } else {
        ("tauri", "localhost")
    };
    url.scheme() == scheme && url.host_str() == Some(host) && url.port().is_none()
}

fn main() -> ExitCode {
    // Started by `ssh` to ask for the passphrase of the operator key: no window.
    if let Some(ended) = spillway_ui_commands::answer_ssh() {
        return ended;
    }
    tauri::Builder::default()
        .invoke_handler(handler())
        .setup(|app| {
            app.manage(Core(App::open().map(Arc::new)));
            WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("Spillway")
                .inner_size(1280.0, 800.0)
                .min_inner_size(800.0, 600.0)
                .on_navigation(own_page)
                .on_new_window(|_, _| NewWindowResponse::Deny)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("cannot run the application");
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_embedded_view_is_reachable() {
        let allows = |url: &str| own_page(&url.parse().unwrap());
        assert!(allows(if cfg!(windows) {
            "http://tauri.localhost/index.html#/tasks"
        } else {
            "tauri://localhost/index.html#/tasks"
        }));
        for url in [
            "https://example.org/",
            "http://localhost:5173/",
            "https://tauri.localhost.example.org/",
            "file:///etc/passwd",
            "data:text/html,x",
        ] {
            assert!(!allows(url), "{url}");
        }
    }
}
