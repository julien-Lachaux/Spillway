//! From the name of a command and its JSON arguments to its JSON result.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use spillway::brief::Content;
use spillway::checks::{Check, Wanted};
use spillway_ui_data::{Notifications, Overrides, Thresholds};

use crate::actions::NewTask;
use crate::approvals::Chosen;
use crate::github_repository::RepositoryPage;
use crate::providers::Wanted as WantedProvider;
use crate::settings::{Defaults, Welcome};
use crate::setup::Page;
use crate::{App, CommandError, Fleet};

/// The names the view invokes.
pub const COMMANDS: [&str; 119] = [
    "list_environments",
    "attention",
    "notices",
    "projects",
    "orchestrators",
    "tasks",
    "local_now",
    "activity",
    "journal",
    "configuration",
    "save_configuration",
    "workspace_up",
    "workspace_down",
    "workspace_down_merged",
    "workspace_open",
    "worktree_remove",
    "route_remove",
    "route_probe",
    "environment_remove",
    "check_environment",
    "task_stop",
    "task_retry",
    "task_approve",
    "task_review",
    "workspaces_on_github",
    "workspace_branch",
    "workspace_publish",
    "workspace_publication",
    "task_publication_recap",
    "task_publish",
    "task_publication",
    "task_sync",
    "task_done",
    "task_create",
    "project_move",
    "project_regroup",
    "project_stop",
    "project_start",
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
    "environment_roles",
    "github_status",
    "github_app",
    "github_app_check",
    "github_access",
    "github_link_start",
    "github_link_poll",
    "deployments",
    "project_check",
    "project_tool_install",
    "github_owners",
    "github_page",
    "github_trust",
    "workstation_key",
    "workstation_key_create",
    "workstation_key_open",
    "workstation_key_recover",
    "project_create",
    "project_deploy",
    "project_step",
    "project_assign",
    "project_abandon",
    "briefs",
    "brief_start",
    "brief_open",
    "brief_save",
    "brief_drop",
    "brief_propose",
    "project_definition",
    "github_unlink",
    "github_repositories",
    "key_check",
    "key_show",
    "environment_limit",
    "environment_runner",
    "identity_status",
    "identity_setup",
    "rules",
    "rule_runs",
    "rule_enable",
    "project_agents",
    "documentation_open",
    "agent_mode",
    "agent_mode_change",
    "agent_choices",
    "agent_choices_change",
    "agent_text",
    "agent_text_change",
    "latest_release",
    "environment_update",
    "model_matrix",
    "github_settings",
    "github_known",
    "github_rule_files",
    "github_repository_open",
    "github_reviews",
    "github_reviews_change",
    "approvals",
    "approve",
    "task_lower_level",
    "trusted_repositories",
    "trust_change",
    "groups",
    "group_save",
    "group_sync",
    "orchestrator_start",
    "orchestrator_stop",
    "provider_settings",
    "provider_save",
    "provider_key",
    "provider_remove",
];

/// The commands the shell answers itself: they are about the application itself and its desktop.
pub const SHELL_COMMANDS: [&str; 4] = ["desktop", "notification_test", "quit", "quit_shown"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Environment {
    environment: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Workspace {
    environment: String,
    slug: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Up {
    environment: String,
    project: String,
    branch: String,
    base: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cloned {
    environment: String,
    project: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OfWorktree {
    environment: String,
    path: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OfRoute {
    environment: String,
    address: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Probed {
    environment: String,
    host: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lowered {
    orchestrator: String,
    task: String,
    level: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OfTask {
    orchestrator: String,
    task: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApproveTask {
    orchestrator: String,
    task: String,
    repository: Option<String>,
    passphrase: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublishWorkspace {
    environment: String,
    slug: String,
    title: String,
    /// The commit the operator was shown.
    commit: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fresh {
    fresh: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Publish {
    orchestrator: String,
    task: String,
    title: String,
    /// The reviewed commit the operator was shown.
    commit: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OfRule {
    orchestrator: String,
    project: String,
    rule: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Enable {
    orchestrator: String,
    project: String,
    rule: String,
    environment: String,
    enabled: bool,
    passphrase: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Approve {
    commands: Vec<Chosen>,
    passphrase: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Trust {
    environment: String,
    repository: String,
    trusted: bool,
    passphrase: Option<String>,
}

/// Without a passphrase: the key has none.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OwnKey {
    passphrase: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Period {
    environment: String,
    from: String,
    to: String,
    step: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Limit {
    environment: String,
    key: String,
    value: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Runner {
    environment: String,
    runner: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Addresses {
    environment: String,
    github: String,
    gitlab: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadProviders {
    environment: String,
    look_for: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveProvider {
    environment: String,
    wanted: WantedProvider,
    /// `false`: only says what would be written.
    write: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProviderKey {
    environment: String,
    provider: String,
    key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OfProvider {
    environment: String,
    provider: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tested {
    provider: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    environment: String,
    version: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Save {
    pub shortcuts_enabled: Option<bool>,
    pub thresholds: Option<Thresholds>,
    pub environment_thresholds: Option<Overrides>,
    pub shortcuts: Option<BTreeMap<String, String>>,
    pub welcome: Option<Welcome>,
    pub notifications: Option<Notifications>,
    pub defaults: Option<Defaults>,
    pub ssh_agent: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Move {
    project: String,
    from: String,
    to: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stop {
    orchestrator: String,
    project: String,
    stop_tasks: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Managed {
    orchestrator: String,
    project: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Marks {
    ids: Vec<String>,
    /// `false` takes the marks off; absent, they are put on.
    read: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Probe {
    name: String,
    address: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Add {
    name: String,
    address: String,
    fingerprint: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Roles {
    environment: String,
    roles: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckApp {
    client_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    environment: String,
    name: String,
    owner: Option<String>,
    public: bool,
    /// With the definition its brief gives.
    brief: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StartBrief {
    repository: String,
    environment: String,
    public: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OneRepository {
    repository: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveBrief {
    repository: String,
    content: Content,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Deploy {
    environment: String,
    repository: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Regroup {
    project: String,
    /// `null`: no group.
    group: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveGroup {
    name: String,
    description: String,
    context: Option<String>,
    create: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OfRepository {
    repository: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChooseReviews {
    repository: String,
    code: String,
    security: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleFiles {
    repository: String,
    rules: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenRepository {
    repository: String,
    page: RepositoryPage,
    rule: Option<u64>,
    pull: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChangeMode {
    repository: String,
    isolation: String,
    image: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChooseAgents {
    repository: String,
    active: BTreeMap<String, bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OfAgent {
    repository: String,
    agent: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WriteAgent {
    repository: String,
    agent: String,
    /// What was there when it was opened.
    read: Option<String>,
    content: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SyncGroup {
    environment: String,
    group: String,
    context: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Listing {
    page: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OfDocumentation {
    language: String,
    page: String,
    part: Option<String>,
}

/// Of a repository to create, by its `name`, or of an existing one.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ToCheck {
    check: Check,
    environment: String,
    repository: Option<String>,
    owner: Option<String>,
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Opened {
    page: Page,
    repository: Option<String>,
}

fn arguments<T: DeserializeOwned>(value: Value) -> Result<T, CommandError> {
    serde_json::from_value(value).map_err(|e| CommandError::new("invalid_request", e.to_string()))
}

fn result<T: Serialize>(done: Result<T, CommandError>) -> Result<Value, CommandError> {
    serde_json::to_value(done?).map_err(|e| CommandError::new("internal", e.to_string()))
}

impl<F: Fleet> App<F> {
    /// Run one command. `args` is an object, empty for a command without arguments. Its failure
    /// is kept in the error log.
    pub fn dispatch(&self, command: &str, args: Value) -> Result<Value, CommandError> {
        let done = self.run(command, args);
        if let Err(error) = &done {
            self.errors.keep(command, error);
        }
        done
    }

    fn run(&self, command: &str, args: Value) -> Result<Value, CommandError> {
        match command {
            "list_environments"
            | "attention"
            | "notices"
            | "projects"
            | "orchestrators"
            | "tasks"
            | "local_now"
            | "activity"
            | "journal"
            | "model_matrix"
            | "configuration"
            | "github_status"
            | "github_app"
            | "github_access"
            | "github_link_start"
            | "github_link_poll"
            | "github_unlink"
            | "github_owners"
            | "github_known"
            | "github_trust"
            | "workstation_key"
            | "project_tool_install"
            | "deployments"
            | "rules"
            | "approvals"
            | "latest_release"
            | "groups"
            | "briefs" => {
                let Nothing {} = arguments(args)?;
                match command {
                    "list_environments" => result(self.list_environments()),
                    "attention" => result(self.attention()),
                    "notices" => result(self.notices()),
                    "projects" => result(self.projects()),
                    "orchestrators" => result(self.orchestrators()),
                    "tasks" => result(self.tasks()),
                    "local_now" => result(self.local_now()),
                    "activity" => result(self.activity()),
                    "journal" => result(self.journal()),
                    "model_matrix" => result(self.model_matrix()),
                    "github_status" => result(self.github_status()),
                    "github_app" => result(self.github_app()),
                    "github_access" => result(self.github_access()),
                    "github_link_start" => result(self.github_link_start()),
                    "github_link_poll" => result(self.github_link_poll()),
                    "github_known" => result(self.github_known()),
                    "github_unlink" => result(self.github_unlink()),
                    "github_trust" => result(self.github_trust()),
                    "github_owners" => result(self.github_owners()),
                    "workstation_key" => result(self.workstation_key()),
                    "project_tool_install" => result(self.project_tool_install()),
                    "deployments" => result(self.deployments()),
                    "rules" => result(self.rules()),
                    "latest_release" => result(self.latest_release()),
                    "approvals" => result(self.approvals()),
                    "groups" => result(self.groups()),
                    "briefs" => result(self.briefs()),
                    _ => result(self.configuration()),
                }
            }
            "environment_probe" => {
                let a: Probe = arguments(args)?;
                result(self.environment_probe(&a.name, &a.address))
            }
            "environment_add" => {
                let a: Add = arguments(args)?;
                result(self.environment_add(&a.name, &a.address, &a.fingerprint))
            }
            "environment_roles" => {
                let a: Roles = arguments(args)?;
                result(self.environment_roles(&a.environment, &a.roles))
            }
            "github_app_check" => {
                let a: CheckApp = arguments(args)?;
                result(self.github_app_check(&a.client_id))
            }
            "project_check" => {
                let a: ToCheck = arguments(args)?;
                let wanted = match (&a.repository, &a.name) {
                    (Some(full), None) if a.owner.is_none() => Wanted::Existing(full),
                    (None, Some(name)) => Wanted::New {
                        owner: a.owner.as_deref(),
                        name,
                    },
                    _ => {
                        return Err(CommandError::new(
                            "invalid_request",
                            "give either a repository, or a name and its owner",
                        ))
                    }
                };
                result(self.project_check(a.check, &a.environment, wanted))
            }
            "github_page" => {
                let a: Opened = arguments(args)?;
                result(self.github_page(a.page, a.repository.as_deref()))
            }
            "workstation_key_create" | "workstation_key_open" | "workstation_key_recover" => {
                let OwnKey { passphrase } = arguments(args)?;
                match command {
                    "workstation_key_create" => result(self.workstation_key_create(passphrase)),
                    "workstation_key_open" => result(self.workstation_key_open(passphrase)),
                    _ => result(self.workstation_key_recover(passphrase)),
                }
            }
            "documentation_open" => {
                let a: OfDocumentation = arguments(args)?;
                result(self.documentation_open(&a.language, &a.page, a.part.as_deref()))
            }
            "project_create" => {
                let a: Create = arguments(args)?;
                let owner = a.owner.as_deref();
                let brief = a.brief.unwrap_or_default();
                result(self.project_create(&a.environment, &a.name, owner, a.public, brief))
            }
            "brief_start" => {
                let a: StartBrief = arguments(args)?;
                result(self.brief_start(&a.repository, &a.environment, a.public))
            }
            "brief_save" => {
                let a: SaveBrief = arguments(args)?;
                result(self.brief_save(&a.repository, a.content))
            }
            "brief_open" | "brief_drop" | "brief_propose" | "project_definition" => {
                let a: OneRepository = arguments(args)?;
                match command {
                    "brief_open" => result(self.brief_open(&a.repository)),
                    "brief_drop" => result(self.brief_drop(&a.repository)),
                    "brief_propose" => result(self.brief_propose(&a.repository)),
                    _ => result(self.project_definition(&a.repository)),
                }
            }
            "project_deploy" | "project_step" | "project_assign" | "project_abandon" => {
                let a: Deploy = arguments(args)?;
                match command {
                    "project_deploy" => result(self.project_deploy(&a.environment, &a.repository)),
                    "project_step" => result(self.project_step(&a.environment, &a.repository)),
                    "project_assign" => result(self.project_assign(&a.environment, &a.repository)),
                    _ => result(self.project_abandon(&a.environment, &a.repository)),
                }
            }
            "project_regroup" => {
                let a: Regroup = arguments(args)?;
                result(self.project_regroup(&a.project, a.group.as_deref()))
            }
            "github_settings" => {
                let a: OfRepository = arguments(args)?;
                result(self.github_settings(&a.repository))
            }
            "github_rule_files" => {
                let a: RuleFiles = arguments(args)?;
                result(self.github_rule_files(&a.repository, &a.rules))
            }
            "github_reviews" => {
                let a: OfRepository = arguments(args)?;
                result(self.github_reviews(&a.repository))
            }
            "github_reviews_change" => {
                let a: ChooseReviews = arguments(args)?;
                result(self.github_reviews_change(&a.repository, &a.code, &a.security))
            }
            "github_repository_open" => {
                let a: OpenRepository = arguments(args)?;
                result(self.github_repository_open(&a.repository, a.page, a.rule, a.pull))
            }
            "agent_mode" => {
                let a: OfRepository = arguments(args)?;
                result(self.agent_mode(&a.repository))
            }
            "agent_mode_change" => {
                let a: ChangeMode = arguments(args)?;
                result(self.agent_mode_change(&a.repository, &a.isolation, a.image.as_deref()))
            }
            "agent_choices" => {
                let a: OfRepository = arguments(args)?;
                result(self.agent_choices(&a.repository))
            }
            "agent_choices_change" => {
                let a: ChooseAgents = arguments(args)?;
                result(self.agent_choices_change(&a.repository, &a.active))
            }
            "agent_text" => {
                let a: OfAgent = arguments(args)?;
                result(self.agent_text(&a.repository, &a.agent))
            }
            "agent_text_change" => {
                let a: WriteAgent = arguments(args)?;
                result(self.agent_text_change(
                    &a.repository,
                    &a.agent,
                    a.read.as_deref(),
                    a.content.as_deref(),
                ))
            }
            "github_repositories" => {
                let a: Listing = arguments(args)?;
                result(self.github_repositories(a.page))
            }
            "save_configuration" => result(self.save_configuration(arguments(args)?)),
            "task_create" => {
                let a: NewTask = arguments(args)?;
                result(self.task_create(a))
            }
            "project_move" => {
                let a: Move = arguments(args)?;
                result(self.project_move(&a.project, &a.from, &a.to))
            }
            "workspace_up" => {
                let a: Up = arguments(args)?;
                let base = a.base.as_deref();
                result(self.workspace_up(&a.environment, &a.project, &a.branch, base))
            }
            "key_check" => {
                let a: Cloned = arguments(args)?;
                result(self.key_check(&a.environment, &a.project))
            }
            "key_show" => {
                let a: Cloned = arguments(args)?;
                result(self.key_show(&a.environment, &a.project))
            }
            "environment_limit" => {
                let a: Limit = arguments(args)?;
                result(self.environment_limit(&a.environment, &a.key, a.value))
            }
            "provider_test" => {
                let a: Tested = arguments(args)?;
                result(self.provider_test(a.provider.as_deref()))
            }
            "provider_settings" => {
                let a: ReadProviders = arguments(args)?;
                result(self.provider_settings(&a.environment, &a.look_for))
            }
            // What does not parse may hold a key at the wrong place: it is not repeated.
            "provider_save" => {
                let a: SaveProvider = arguments(args).map_err(|_| {
                    CommandError::new("invalid_request", "not the description of a provider")
                })?;
                result(self.provider_save(&a.environment, &a.wanted, a.write))
            }
            "provider_key" => {
                let a: ProviderKey = arguments(args)
                    .map_err(|_| CommandError::new("invalid_request", "give the key as a text"))?;
                result(self.provider_key(&a.environment, &a.provider, a.key))
            }
            "provider_remove" => {
                let a: OfProvider = arguments(args)?;
                result(self.provider_remove(&a.environment, &a.provider))
            }
            "environment_update" => {
                let a: Update = arguments(args)?;
                result(self.environment_update(&a.environment, &a.version))
            }
            "environment_runner" => {
                let a: Runner = arguments(args)?;
                result(self.environment_runner(&a.environment, a.runner.as_deref()))
            }
            "identity_setup" => {
                // What does not parse may hold an address: it is not repeated.
                let a: Addresses = arguments(args).map_err(|_| {
                    CommandError::new("invalid_request", "give the two e-mail addresses")
                })?;
                result(self.identity_setup(&a.environment, &a.github, &a.gitlab))
            }
            "project_stop" => {
                let a: Stop = arguments(args)?;
                result(self.project_stop(&a.orchestrator, &a.project, a.stop_tasks))
            }
            "project_start" => {
                let a: Managed = arguments(args)?;
                result(self.project_start(&a.orchestrator, &a.project))
            }
            "rule_runs" => {
                let a: OfRule = arguments(args)?;
                result(self.rule_runs(&a.orchestrator, &a.project, &a.rule))
            }
            "rule_enable" => {
                let a: Enable = arguments(args)?;
                result(self.rule_enable(
                    &a.orchestrator,
                    &a.project,
                    &a.rule,
                    &a.environment,
                    a.enabled,
                    a.passphrase,
                ))
            }
            "approve" => {
                let a: Approve = arguments(args)?;
                result(self.approve(&a.commands, a.passphrase))
            }
            "trust_change" => {
                let a: Trust = arguments(args)?;
                result(self.trust_change(&a.environment, &a.repository, a.trusted, a.passphrase))
            }
            "project_agents" => {
                let a: Cloned = arguments(args)?;
                result(self.project_agents(&a.environment, &a.project))
            }
            "group_save" => {
                let a: SaveGroup = arguments(args)?;
                let context = a.context.as_deref();
                result(self.group_save(&a.name, &a.description, context, a.create))
            }
            "group_sync" => {
                let a: SyncGroup = arguments(args)?;
                result(self.group_sync(&a.environment, &a.group, &a.context))
            }
            "orchestrator_start" | "orchestrator_stop" => {
                let Nothing {} = arguments(args)?;
                match command {
                    "orchestrator_start" => result(self.orchestrator_start()),
                    _ => result(self.orchestrator_stop()),
                }
            }
            "worktree_remove" => {
                let a: OfWorktree = arguments(args)?;
                result(self.worktree_remove(&a.environment, &a.path))
            }
            "route_remove" => {
                let a: OfRoute = arguments(args)?;
                result(self.route_remove(&a.environment, &a.address))
            }
            "route_probe" => {
                let a: Probed = arguments(args)?;
                result(self.route_probe(&a.environment, &a.host))
            }
            "check_environment"
            | "environment_remove"
            | "identity_status"
            | "list_runs"
            | "list_worktrees"
            | "list_routes"
            | "trusted_repositories" => {
                let Environment { environment } = arguments(args)?;
                match command {
                    "check_environment" => result(self.check_environment(&environment)),
                    "environment_remove" => result(self.environment_remove(&environment)),
                    "identity_status" => result(self.identity_status(&environment)),
                    "list_runs" => result(self.list_runs(&environment)),
                    "trusted_repositories" => result(self.trusted_repositories(&environment)),
                    "list_worktrees" => result(self.list_worktrees(&environment)),
                    _ => result(self.list_routes(&environment)),
                }
            }
            "workspace_down"
            | "workspace_down_merged"
            | "workspace_open"
            | "workspace_branch"
            | "workspace_publication"
            | "containers"
            | "logs" => {
                let a: Workspace = arguments(args)?;
                match command {
                    "workspace_down" => result(self.workspace_down(&a.environment, &a.slug)),
                    "workspace_down_merged" => {
                        result(self.workspace_down_merged(&a.environment, &a.slug))
                    }
                    "workspace_open" => result(self.workspace_open(&a.environment, &a.slug)),
                    "workspace_branch" => result(self.workspace_branch(&a.environment, &a.slug)),
                    "workspace_publication" => {
                        result(Ok(self.workspace_publication(&a.environment, &a.slug)))
                    }
                    "containers" => result(self.containers(&a.environment, &a.slug)),
                    _ => result(self.logs(&a.environment, &a.slug)),
                }
            }
            "workspace_publish" => {
                let a: PublishWorkspace = arguments(args)?;
                result(self.workspace_publish(&a.environment, &a.slug, &a.title, &a.commit))
            }
            "workspaces_on_github" => {
                let a: Fresh = arguments(args)?;
                result(self.workspaces_on_github(a.fresh.unwrap_or(false)))
            }
            "task_publish" => {
                let a: Publish = arguments(args)?;
                result(self.task_publish(&a.orchestrator, &a.task, &a.title, &a.commit))
            }
            "task_stop"
            | "task_retry"
            | "task_review"
            | "task_publication_recap"
            | "task_publication"
            | "task_sync"
            | "task_done" => {
                let a: OfTask = arguments(args)?;
                match command {
                    "task_review" => result(self.task_review(&a.orchestrator, &a.task)),
                    "task_publication_recap" => {
                        result(self.task_publication_recap(&a.orchestrator, &a.task))
                    }
                    "task_publication" => {
                        result(Ok(self.task_publication(&a.orchestrator, &a.task)))
                    }
                    "task_sync" => result(self.task_sync(&a.orchestrator, &a.task)),
                    "task_done" => result(self.task_done(&a.orchestrator, &a.task)),
                    "task_stop" => result(self.task_stop(&a.orchestrator, &a.task)),
                    _ => result(self.task_retry(&a.orchestrator, &a.task)),
                }
            }
            "task_approve" => {
                let a: ApproveTask = arguments(args)?;
                result(self.task_approve(&a.orchestrator, &a.task, a.repository, a.passphrase))
            }
            "task_lower_level" => {
                let a: Lowered = arguments(args)?;
                result(self.task_lower_level(&a.orchestrator, &a.task, a.level))
            }
            "mark_read" => {
                let a: Marks = arguments(args)?;
                result(self.mark_read(&a.ids, a.read.unwrap_or(true)))
            }
            "history" => {
                let a: Period = arguments(args)?;
                result(self.history(&a.environment, &a.from, &a.to, a.step))
            }
            _ => Err(CommandError::new(
                "unknown_command",
                format!("'{command}' is not a command of the interface"),
            )),
        }
    }
}
