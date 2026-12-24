import type { DataClient } from "./client";

/** `invoke` of Tauri, or anything that runs a command of the core by its name. */
export type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>;

/** What a command fails with (`spillway-ui-commands`). */
function failure(error: unknown): Error {
  const { code, message } = (error ?? {}) as { code?: unknown; message?: unknown };
  if (typeof code !== "string") return new Error(String(error));
  return new Error(typeof message === "string" && message ? `${message} (${code})` : code);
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

  return {
    listEnvironments: () => call("list_environments"),
    attention: () => call("attention"),
    projects: () => call("projects"),
    orchestrators: () => call("orchestrators"),
    tasks: () => call("tasks"),
    activity: () => call("activity"),
    journal: () => call("journal"),
    configuration: () => call("configuration"),
    saveConfiguration: (change) => call("save_configuration", { ...change }),
    testProviders: () => call("provider_test"),
    createTask: ({ type, ...task }) => call("task_create", { ...task, task_type: type }),
    moveProject: (project, from, to) => call("project_move", { project, from, to }),
    workspaceDown: (environment, slug) => call("workspace_down", { environment, slug }),
    checkEnvironment: (environment) => call("check_environment", { environment }),
    stopTask: (orchestrator, task) => call("task_stop", { orchestrator, task }),
    retryTask: (orchestrator, task) => call("task_retry", { orchestrator, task }),
    approveTask: (orchestrator, task) => call("task_approve", { orchestrator, task }),
    markRead: (ids) => call("mark_read", { ids }),
    history: (environment, from, to, step) => call("history", { environment, from, to, step }),
    listRuns: (environment) => call("list_runs", { environment }),
    listWorktrees: (environment) => call("list_worktrees", { environment }),
    listRoutes: (environment) => call("list_routes", { environment }),
    containers: (environment, slug) => call("containers", { environment, slug }),
    logs: (environment, slug) => call("logs", { environment, slug }),
  };
}
