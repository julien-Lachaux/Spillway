//! The desktop application: one window showing the view, and the commands of
//! `spillway-ui-commands`. Everything the commands do is in that crate; nothing is decided here.
//! `desktop.rs` has what belongs to the desktop: alerts, the icon and the background; `single.rs`
//! has what a second launch does.

// No console window on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod desktop;
mod single;

use std::process::ExitCode;
use std::sync::Arc;

use serde_json::{json, Value};
use spillway_ui_commands::{App, CommandError};
use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, Manager, State, Url, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use desktop::Desktop;
use single::Launch;

/// The one `App`, or why it could not be opened: every command then answers with that.
struct Core {
    app: Result<Arc<App>, CommandError>,
    desktop: Arc<Desktop>,
}

impl Core {
    /// A command blocks while environments are asked: it runs off the threads of the interface.
    async fn run(&self, command: &'static str, args: Value) -> Result<Value, CommandError> {
        let app = self.app.clone()?;
        let answer = blocking(move || app.dispatch(command, args)).await?;
        // The icon follows its setting at once.
        if command == "save_configuration" && answer.is_ok() {
            self.desktop.refresh();
        }
        answer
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
            tauri::generate_handler![$($name),*, desktop, notification_test, quit, quit_shown]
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
    local_now();
    activity();
    journal();
    configuration();
    save_configuration(shortcuts_enabled: Option<bool>, thresholds: Option<Value>, environment_thresholds: Option<Value>, shortcuts: Option<Value>, welcome: Option<Value>, notifications: Option<Value>, defaults: Option<Value>, ssh_agent: Option<bool>);
    workspace_up(environment: String, project: String, branch: String, base: Option<String>);
    workspace_down(environment: String, slug: String);
    workspace_down_merged(environment: String, slug: String);
    workspace_open(environment: String, slug: String);
    worktree_remove(environment: String, path: String);
    route_remove(environment: String, address: String);
    route_probe(environment: String, host: String);
    environment_remove(environment: String);
    check_environment(environment: String);
    task_stop(orchestrator: String, task: String);
    task_retry(orchestrator: String, task: String);
    task_approve(orchestrator: String, task: String, repository: Option<String>, passphrase: Option<String>);
    task_review(orchestrator: String, task: String);
    workspaces_on_github(fresh: Option<bool>);
    workspace_branch(environment: String, slug: String);
    workspace_publish(environment: String, slug: String, title: String, commit: String);
    workspace_publication(environment: String, slug: String);
    task_publication_recap(orchestrator: String, task: String);
    task_publish(orchestrator: String, task: String, title: String, commit: String);
    task_publication(orchestrator: String, task: String);
    task_sync(orchestrator: String, task: String);
    task_done(orchestrator: String, task: String);
    task_create(orchestrator: String, project: String, title: String, task_type: String, instructions: String, level: u32, agent: String, language: Option<String>, environment: Option<String>, card: Option<Value>);
    project_move(project: String, from: String, to: String);
    project_regroup(project: String, group: Option<String>);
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
    github_app_check(client_id: String);
    github_access();
    github_link_start();
    github_link_poll();
    deployments();
    project_check(check: String, environment: String, repository: Option<String>, owner: Option<String>, name: Option<String>);
    project_tool_install();
    github_owners();
    github_page(page: String, repository: Option<String>);
    github_trust();
    workstation_key();
    workstation_key_create(passphrase: Option<String>);
    workstation_key_open(passphrase: Option<String>);
    workstation_key_recover(passphrase: Option<String>);
    project_create(environment: String, name: String, owner: Option<String>, public: bool, brief: Option<bool>);
    project_deploy(environment: String, repository: String);
    project_step(environment: String, repository: String);
    project_assign(environment: String, repository: String);
    project_abandon(environment: String, repository: String);
    briefs();
    brief_start(repository: String, environment: String, public: bool);
    brief_open(repository: String);
    brief_save(repository: String, content: Value);
    brief_drop(repository: String);
    brief_propose(repository: String);
    project_definition(repository: String);
    github_unlink();
    github_repositories(page: u32);
    key_check(environment: String, project: String);
    key_show(environment: String, project: String);
    environment_limit(environment: String, key: String, value: u32);
    environment_runner(environment: String, runner: Option<String>);
    identity_status(environment: String);
    identity_setup(environment: String, github: String, gitlab: String);
    rules();
    rule_runs(orchestrator: String, project: String, rule: String);
    rule_enable(orchestrator: String, project: String, rule: String, environment: String, enabled: bool, passphrase: Option<String>);
    project_agents(environment: String, project: String);
    documentation_open(language: String, page: String, part: Option<String>);
    agent_mode(repository: String);
    agent_mode_change(repository: String, isolation: String, image: Option<String>);
    agent_choices(repository: String);
    agent_choices_change(repository: String, active: Value);
    agent_text(repository: String, agent: String);
    agent_text_change(repository: String, agent: String, read: Option<String>, content: Option<String>);
    latest_release();
    environment_update(environment: String, version: String);
    model_matrix();
    github_settings(repository: String);
    github_known();
    github_rule_files(repository: String, rules: Vec<String>);
    github_repository_open(repository: String, page: String, rule: Option<u64>, pull: Option<u64>);
    github_reviews(repository: String);
    github_reviews_change(repository: String, code: String, security: String);
    approvals();
    approve(commands: Vec<Value>, passphrase: Option<String>);
    task_lower_level(orchestrator: String, task: String, level: u32);
    trusted_repositories(environment: String);
    trust_change(environment: String, repository: String, trusted: bool, passphrase: Option<String>);
    groups();
    group_save(name: String, description: String, context: Option<String>, create: bool);
    group_sync(environment: String, group: String, context: String);
    provider_settings(environment: String, look_for: Vec<String>);
    provider_save(environment: String, wanted: Value, write: bool);
    provider_key(environment: String, provider: String, key: String);
    provider_remove(environment: String, provider: String);
    orchestrator_start();
    orchestrator_stop();
}

/// What this desktop allows, and whether alerts are paused.
#[tauri::command]
async fn desktop(state: State<'_, Arc<Desktop>>) -> Result<Value, CommandError> {
    let paused = state.paused();
    let tray = blocking(desktop::shows_icons).await?;
    Ok(json!({ "tray": tray, "paused": paused }))
}

#[tauri::command]
async fn notification_test() -> Result<(), CommandError> {
    blocking(|| desktop::tell("Spillway", "Ceci est une notification de test."))
        .await?
        .map_err(|e| CommandError::new("notification_failed", e))
}

/// `stop`: once the agents that would go on alone are stopped. One that cannot be keeps it open.
#[tauri::command]
async fn quit(app: AppHandle, core: State<'_, Core>, stop: bool) -> Result<(), CommandError> {
    if stop {
        let core = core.app.clone()?;
        blocking(move || core.stop_agents()).await??;
    }
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn quit_shown(state: State<'_, Arc<Desktop>>) {
    state.quit_shown();
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<T, CommandError> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| CommandError::new("internal", e.to_string()))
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

/// A link of the view: the browser of the workstation opens it, never a window of the application.
fn follow(url: Url) {
    std::thread::spawn(move || {
        if spillway_ui_commands::follow_link(url.as_str()).is_err() {
            let _ = desktop::tell(
                "Spillway",
                "Ce lien n'a pas pu être ouvert dans le navigateur.",
            );
        }
    });
}

fn main() -> ExitCode {
    // Started by `ssh` to ask for the passphrase of the operator key: no window.
    if let Some(ended) = spillway_ui_commands::answer_ssh() {
        return ended;
    }
    let running = match single::claim() {
        Launch::First(running) => running,
        Launch::Second => return ExitCode::SUCCESS,
    };
    tauri::Builder::default()
        .invoke_handler(handler())
        .setup(move |app| {
            let core = App::open().map(Arc::new);
            let desktop = Desktop::start(app.handle(), core.as_ref().ok().cloned());
            app.manage(desktop.clone());
            app.manage(Core { app: core, desktop });
            WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("Spillway")
                .inner_size(1280.0, 800.0)
                .min_inner_size(800.0, 600.0)
                // The view draws the bar of the window and its three buttons.
                .decorations(false)
                .on_navigation(own_page)
                .on_new_window(|url, _| {
                    follow(url);
                    NewWindowResponse::Deny
                })
                .build()?;
            let app = app.handle().clone();
            running.answer(move || desktop::open(&app));
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let desktop: State<Arc<Desktop>> = window.state();
                api.prevent_close();
                if !(desktop.stays() && window.hide().is_ok()) {
                    desktop.leave(window.app_handle());
                }
            }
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
