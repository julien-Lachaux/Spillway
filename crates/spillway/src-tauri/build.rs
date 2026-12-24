/// The commands of the application. Declaring them here makes each one need a permission of
/// `capabilities/main.json`.
const COMMANDS: &[&str] = &[
    "list_environments",
    "attention",
    "projects",
    "orchestrators",
    "tasks",
    "activity",
    "journal",
    "configuration",
    "save_configuration",
    "workspace_down",
    "check_environment",
    "task_stop",
    "task_retry",
    "task_approve",
    "task_create",
    "project_move",
    "provider_test",
    "mark_read",
    "history",
    "list_runs",
    "list_worktrees",
    "list_routes",
    "containers",
    "logs",
];

fn main() {
    let manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("cannot build the shell of the application");
}
