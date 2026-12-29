import type { DataClient } from "./client";
import { CommandFailure } from "../failure";
import type { KeyState, ModeChange, Passed, PullRequest } from "./types";

/** `invoke` of Tauri, or anything that runs a command of the core by its name. */
export type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>;

/** What a command fails with (`spillway-ui-commands`). */
function failure(error: unknown): Error {
  const { code, message, subject } = (error ?? {}) as Record<string, unknown>;
  if (typeof code !== "string") return new Error(String(error));
  return new CommandFailure(
    code,
    typeof message === "string" ? message : "",
    typeof subject === "string" ? subject : null,
  );
}

/**
 * The data of the Rust core: one command per method, arguments under the names of the contract
 * (`specs/spec-ui-data.md`).
 */
export function tauriClient(invoke: Invoke): DataClient {
  async function call<T>(command: string, args: Record<string, unknown> = {}): Promise<T> {
    try {
      return (await invoke(command, args)) as T;
    } catch (error) {
      throw failure(error);
    }
  }

  const login = async (answer: Promise<{ login: string | null }>) => (await answer).login;

  return {
    listEnvironments: () => call("list_environments"),
    attention: () => call("attention"),
    notices: () => call("notices"),
    projects: () => call("projects"),
    orchestrators: () => call("orchestrators"),
    startOrchestrator: () => call("orchestrator_start"),
    stopOrchestrator: () => call("orchestrator_stop"),
    tasks: () => call("tasks"),
    localNow: () => call("local_now"),
    activity: () => call("activity"),
    journal: () => call("journal"),
    configuration: () => call("configuration"),
    saveConfiguration: (change) => call("save_configuration", { ...change }),
    testProviders: (provider) => call("provider_test", { provider: provider ?? null }),
    providerSettings: (environment, lookFor) => call("provider_settings", { environment, look_for: lookFor }),
    saveProvider: (environment, wanted, write) => call("provider_save", { environment, wanted, write }),
    saveProviderKey: (environment, provider, key) => call("provider_key", { environment, provider, key }),
    removeProvider: (environment, provider) => call("provider_remove", { environment, provider }),
    modelMatrix: () => call("model_matrix"),
    desktop: () => call("desktop"),
    testNotification: () => call("notification_test"),
    quitShown: () => call("quit_shown"),
    quit: (stop) => call("quit", { stop }),
    createTask: ({ type, ...task }) => call("task_create", { ...task, task_type: type }),
    moveProject: (project, from, to) => call("project_move", { project, from, to }),
    stopProject: (orchestrator, project, stopTasks) =>
      call("project_stop", { orchestrator, project, stop_tasks: stopTasks }),
    startProject: (orchestrator, project) => call("project_start", { orchestrator, project }),
    startWorkspace: (workspace) => call("workspace_up", { ...workspace }),
    openWorkspace: (environment, slug) => call("workspace_open", { environment, slug }),
    removeWorktree: (environment, path) => call("worktree_remove", { environment, path }),
    latestRelease: async () => ((await call("latest_release")) as { latest: string | null }).latest,
    requestUpdate: async (environment, version) =>
      ((await call("environment_update", { environment, version })) as { pending: boolean }).pending,
    requestLimit: async (environment, key, value) =>
      ((await call("environment_limit", { environment, key, value })) as { pending: boolean }).pending,
    requestRoles: async (environment, roles) =>
      ((await call("environment_roles", { environment, roles })) as { pending: boolean }).pending,
    requestRunner: async (environment, runner) =>
      ((await call("environment_runner", { environment, runner })) as { pending: boolean }).pending,
    identityStatus: (environment) => call("identity_status", { environment }),
    setUpIdentity: (environment, github, gitlab) =>
      call("identity_setup", { environment, github, gitlab }),
    checkKey: async (environment, project) =>
      ((await call("key_check", { environment, project })) as { state: KeyState }).state,
    showKey: (environment, project) => call("key_show", { environment, project }),
    repositorySettings: (repository) => call("github_settings", { repository }),
    knownSettings: () => call("github_known"),
    writeRuleFiles: (repository, rules) => call("github_rule_files", { repository, rules }),
    openRepositoryPage: (repository, page) => {
      const wanted =
        typeof page === "string"
          ? { page }
          : "rule" in page
            ? { page: "rule", rule: page.rule }
            : { page: "pull", pull: page.pull };
      return call("github_repository_open", { repository, ...wanted });
    },
    requiredReviews: (repository) => call("github_reviews", { repository }),
    changeReviews: (repository, code, security) => call("github_reviews_change", { repository, code, security }),
    regroupProject: (project, group) => call("project_regroup", { project, group }),
    removeRoute: (environment, address) => call("route_remove", { environment, address }),
    probeRoute: (environment, host) => call("route_probe", { environment, host }),
    removeEnvironment: (environment) => call("environment_remove", { environment }),
    workspaceDown: (environment, slug) => call("workspace_down", { environment, slug }),
    workspaceDownMerged: (environment, slug) => call("workspace_down_merged", { environment, slug }),
    checkEnvironment: (environment) => call("check_environment", { environment }),
    stopTask: (orchestrator, task) => call("task_stop", { orchestrator, task }),
    retryTask: (orchestrator, task) => call("task_retry", { orchestrator, task }),
    workspacesOnGithub: (fresh) => call("workspaces_on_github", { fresh }),
    workspaceBranch: (environment, slug) => call("workspace_branch", { environment, slug }),
    publishWorkspace: (environment, slug, title, commit) => call("workspace_publish", { environment, slug, title, commit }),
    workspacePublication: (environment, slug) => call("workspace_publication", { environment, slug }),
    publicationRecap: (orchestrator, task) => call("task_publication_recap", { orchestrator, task }),
    publishTask: (orchestrator, task, title, commit) => call("task_publish", { orchestrator, task, title, commit }),
    publication: (orchestrator, task) => call("task_publication", { orchestrator, task }),
    syncTask: (orchestrator, task) => call("task_sync", { orchestrator, task }),
    finishTask: (orchestrator, task) => call("task_done", { orchestrator, task }),
    reviewTaskAgain: (orchestrator, task) => call("task_review", { orchestrator, task }),
    approveTask: (orchestrator, task, approval) => call("task_approve", { orchestrator, task, ...approval }),
    rules: () => call("rules"),
    ruleRuns: (orchestrator, project, rule) => call("rule_runs", { orchestrator, project, rule }),
    enableRule: (orchestrator, project, rule, environment, enabled, passphrase) =>
      call("rule_enable", { orchestrator, project, rule, environment, enabled, passphrase }),
    approvals: () => call("approvals"),
    approve: (commands, passphrase) => call("approve", { commands, passphrase }),
    projectAgents: (environment, project) => call("project_agents", { environment, project }),
    agentMode: (repository) => call("agent_mode", { repository }),
    changeAgentMode: async (repository, isolation, image) =>
      ((await call("agent_mode_change", { repository, isolation, image })) as { pull_request: ModeChange | null })
        .pull_request,
    agentSettings: (repository) => call("agent_choices", { repository }),
    changeAgents: async (repository, active) =>
      ((await call("agent_choices_change", { repository, active })) as { pull_request: PullRequest | null }).pull_request,
    agentTexts: (repository, agent) => call("agent_text", { repository, agent }),
    changeAgentText: async (repository, agent, read, content) =>
      ((await call("agent_text_change", { repository, agent, read, content })) as { pull_request: PullRequest | null }).pull_request,
    lowerTaskLevel: (orchestrator, task, level) =>
      call("task_lower_level", { orchestrator, task, level }),
    trustedRepositories: (environment) => call("trusted_repositories", { environment }),
    changeTrust: (environment, repository, trusted, passphrase) =>
      call("trust_change", { environment, repository, trusted, passphrase }),
    groups: () => call("groups"),
    saveGroup: (values) => call("group_save", { ...values }),
    syncGroup: (environment, group, context) => call("group_sync", { environment, group, context }),
    markRead: (ids, read = true) => call("mark_read", { ids, read }),
    probeEnvironment: (name, address) => call("environment_probe", { name, address }),
    addEnvironment: (name, address, fingerprint) =>
      call("environment_add", { name, address, fingerprint }),
    githubStatus: () => login(call("github_status")),
    githubApp: () => call("github_app"),
    openDocumentation: (language, page, part) => call("documentation_open", { language, page, part }),
    checkGithubApp: (clientId) => call("github_app_check", { client_id: clientId }),
    githubAccess: () => call("github_access"),
    startGithubLink: () => call("github_link_start"),
    pollGithubLink: () => login(call("github_link_poll")),
    unlinkGithub: () => call("github_unlink"),
    githubRepositories: (page) => call("github_repositories", { page }),
    githubOwners: () => call("github_owners"),
    openGithubPage: (page, repository) =>
      call("github_page", repository === undefined ? { page } : { page, repository }),
    trustGithub: () => call("github_trust"),
    workstationKey: async () =>
      ((await call("workstation_key")) as { public_key: string | null }).public_key,
    createWorkstationKey: async (passphrase) =>
      ((await call("workstation_key_create", { passphrase })) as { public_key: string }).public_key,
    openWorkstationKey: (passphrase) => call("workstation_key_open", { passphrase }),
    recoverWorkstationKey: async (passphrase) =>
      ((await call("workstation_key_recover", { passphrase })) as { public_key: string }).public_key,
    checkProject: async (check, environment, wanted) =>
      ((await call("project_check", { check, environment, ...wanted })) as { passed: Passed }).passed,
    installProjectTool: () => call("project_tool_install"),
    deployments: () => call("deployments"),
    createProject: (repository) => call("project_create", { ...repository }),
    deployProject: (environment, repository) =>
      call("project_deploy", { environment, repository }),
    stepDeployment: (environment, repository) =>
      call("project_step", { environment, repository }),
    assignProject: (environment, repository) => call("project_assign", { environment, repository }),
    abandonDeployment: (environment, repository) =>
      call("project_abandon", { environment, repository }),
    briefs: () => call("briefs"),
    startBrief: (repository, environment, isPublic) =>
      call("brief_start", { repository, environment, public: isPublic }),
    openBrief: (repository) => call("brief_open", { repository }),
    saveBrief: (repository, content) => call("brief_save", { repository, content }),
    dropBrief: async (repository) => void (await call("brief_drop", { repository })),
    proposeBrief: (repository) => call("brief_propose", { repository }),
    projectDefinition: (repository) => call("project_definition", { repository }),
    history: (environment, from, to, step) => call("history", { environment, from, to, step }),
    listRuns: (environment) => call("list_runs", { environment }),
    listWorktrees: (environment) => call("list_worktrees", { environment }),
    listRoutes: (environment) => call("list_routes", { environment }),
    containers: (environment, slug) => call("containers", { environment, slug }),
    logs: (environment, slug) => call("logs", { environment, slug }),
  };
}
