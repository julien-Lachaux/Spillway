// What the view derives to display the data. What needs attention and the grouping of projects
// are computed by the Rust core.
import type { InjectionKey, Ref } from "vue";

import type {
  EnvironmentSnapshot,
  Issue,
  ProjectGroup,
  Repository,
  Role,
  TrackedTask,
  Workspace,
} from "./data/types";
import { href } from "./route";
import { text } from "./strings";

/** Default resource alert thresholds (2026-12-19): client configuration. */
export const thresholds = { cpu: 85, memory: 85 };

/** Those of the configuration, given by the app to what draws a measure. */
export const thresholdsKey: InjectionKey<Ref<typeof thresholds>> = Symbol("thresholds");

export function environmentName(environment: EnvironmentSnapshot): string {
  return environment.name ?? environment.address ?? "?";
}

/** An environment whose roles are not known is taken to run workspaces. */
export function hasRole(environment: EnvironmentSnapshot, role: Role): boolean {
  const roles = environment.info?.roles;
  return roles ? roles.includes(role) : role === "dev";
}

export function memoryPercent(used: number, total: number): number {
  return total > 0 ? Math.round((used / total) * 100) : 0;
}

/** Workspaces and their limit on the `dev` environments whose data is known. */
export function workspaceLoad(environments: EnvironmentSnapshot[]) {
  let used = 0;
  let limit = 0;
  let count = 0;
  for (const environment of environments) {
    if (!environment.info || !environment.workspaces || !hasRole(environment, "dev")) continue;
    used += environment.workspaces.length;
    limit += environment.info.limits.max_workspaces;
    count += 1;
  }
  return { used, limit, count };
}

/**
 * Where a task runs, `null` while it is not chosen. `local`, for an orchestrator, is its own
 * environment.
 */
export function executionEnvironment({ orchestrator, task }: TrackedTask): string | null {
  if (task.environment === "automatic") return null;
  return task.environment === "local" ? orchestrator : task.environment;
}

/** The workspace where a task's work can be tried: the review's, else the task's own. */
export function taskWorkspace(tracked: TrackedTask, environments: EnvironmentSnapshot[]) {
  const slug = tracked.task.review?.workspace ?? tracked.task.workspace;
  const name = executionEnvironment(tracked);
  if (slug === null || name === null) return null;
  const environment = environments.find((e) => e.name === name);
  const workspace = environment?.workspaces?.find((w) => w.slug === slug);
  return { slug, environment: name, reachable: environment?.status === "ok", workspace };
}

/** The address of a Trello card, only for an id that can be nothing else than one. */
export function cardUrl(id: string): string | null {
  return /^[A-Za-z0-9]+$/.test(id) ? `https://trello.com/c/${id}` : null;
}

/** An issue of the core, in the words of the interface. */
export function describe(issue: Issue) {
  const name = issue.environment;
  const words = (title: string, detail: string, task?: string) => ({
    title,
    detail,
    href:
      task !== undefined
        ? href("tasks", `${name}/${task}`)
        : issue.named
          ? href("environments", name)
          : null,
  });
  switch (issue.type) {
    case "status":
      return words(text.issue[issue.status](name), issue.reason ?? "");
    case "limit":
      return words(text.issue.limit(name), text.issue.limitDetail(issue.used, issue.limit));
    case "cpu":
    case "memory":
      return words(
        text.issue.threshold(text.measure[issue.type], name),
        text.issue.thresholdDetail(issue.value, issue.threshold),
      );
    case "workspace-failed":
      return words(text.issue.failed(issue.slug), issue.message ?? name);
    case "workspace-containers":
      return words(text.issue.containers(issue.slug), name);
    case "check":
      return words(text.issue.check(name), issue.message);
    case "warning":
      return words(text.issue.warning(name), issue.message);
    case "update":
      return words(text.issue.update(name, issue.version), issue.message ?? "");
    case "task-failed":
      return words(text.issue.taskFailed(issue.title), issue.error ?? name, issue.task);
    case "task-approval":
      return words(text.issue.taskApproval(issue.title), name, issue.task);
    case "task-review":
      return words(text.issue.taskReview(issue.title), name, issue.task);
  }
}

/** The `dev` environments whose runs go to this one. */
export function feeders(environments: EnvironmentSnapshot[], runner: string): EnvironmentSnapshot[] {
  return environments.filter((e) => e.info?.runner === runner);
}

type Named = EnvironmentSnapshot & { name: string };

export interface Project {
  id: string;
  group: string | null;
  clones: { environment: Named; repository: Repository }[];
  workspaces: { environment: Named; workspace: Workspace }[];
}

/** The core's project, with the snapshot of each environment it names. */
export function linked(project: ProjectGroup, environments: EnvironmentSnapshot[]): Project {
  const named = <T extends { environment: string }>(items: T[]) =>
    items.flatMap((item) => {
      const found = environments.find((e): e is Named => e.name === item.environment);
      return found ? [{ ...item, environment: found }] : [];
    });
  return { ...project, clones: named(project.clones), workspaces: named(project.workspaces) };
}

/** Named environments that run workspaces but never said which repositories they hold. */
export function unreadRepositories(environments: EnvironmentSnapshot[]): string[] {
  return environments
    .filter((e) => e.name !== null && hasRole(e, "dev") && !e.repositories)
    .map(environmentName);
}
