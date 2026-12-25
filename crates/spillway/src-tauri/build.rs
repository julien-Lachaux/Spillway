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
    "workspace_up",
    "workspace_down",
    "workspace_open",
    "worktree_remove",
    "route_remove",
    "route_probe",
    "environment_remove",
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
    "environment_probe",
    "environment_add",
    "github_status",
    "github_link_start",
    "github_link_poll",
    "deployments",
    "project_create",
    "project_deploy",
    "project_step",
    "project_abandon",
    "github_unlink",
    "github_repositories",
    "key_check",
    "environment_limit",
];

fn main() {
    let manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("cannot build the shell of the application");
}
