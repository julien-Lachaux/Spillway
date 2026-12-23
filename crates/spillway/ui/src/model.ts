// What the view derives from the data: nothing here comes from an environment as such.
import type { EnvironmentSnapshot, Repository, Role, Workspace } from "./data/types";
import { href } from "./route";
import { text } from "./strings";

/** Default resource alert thresholds (2026-12-19): client configuration, display only. */
export const thresholds = { cpu: 85, memory: 85 };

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

export interface Issue {
  key: string;
  severity: "danger" | "warning";
  title: string;
  detail: string;
  href: string | null;
}

/**
 * What waits for the operator. Current measures and states are only judged on a reachable
 * environment: old data raises nothing but "unreachable".
 */
export function attention(environments: EnvironmentSnapshot[]): Issue[] {
  const issues: Issue[] = [];
  for (const environment of environments) {
    const name = environmentName(environment);
    const link = environment.name === null ? null : href("environments", environment.name);
    const add = (severity: Issue["severity"], kind: string, title: string, detail: string) =>
      issues.push({ key: `${name}/${kind}`, severity, title, detail, href: link });

    if (environment.status !== "ok") {
      const severity = environment.status === "unconfirmed" ? "warning" : "danger";
      add(severity, "status", text.issue[environment.status](name), environment.reason ?? "");
      continue;
    }
    const { info, stats, workspaces } = environment;
    if (info && workspaces && hasRole(environment, "dev")) {
      const limit = info.limits.max_workspaces;
      if (workspaces.length >= limit) {
        add("warning", "limit", text.issue.limit(name), text.issue.limitDetail(workspaces.length, limit));
      }
    }
    if (stats) {
      const measures = [
        ["cpu", Math.round(stats.cpu_percent)],
        ["memory", memoryPercent(stats.mem_used_bytes, stats.mem_total_bytes)],
      ] as const;
      for (const [measure, value] of measures) {
        if (value < thresholds[measure]) continue;
        add(
          value >= 100 ? "danger" : "warning",
          measure,
          text.issue.threshold(text.measure[measure], name),
          text.issue.thresholdDetail(value, thresholds[measure]),
        );
      }
    }
    for (const workspace of workspaces ?? []) {
      if (workspace.state === "failed") {
        add("danger", `failed/${workspace.slug}`, text.issue.failed(workspace.slug), workspace.error?.message ?? name);
      }
      if (workspace.warnings.length > 0) {
        add("warning", `limits/${workspace.slug}`, text.issue.containers(workspace.slug), name);
      }
    }
    for (const check of environment.checks ?? []) {
      if (!check.ok) add("warning", `check/${check.id}`, text.issue.check(name), check.message);
    }
    for (const warning of info?.warnings ?? []) {
      add("warning", `warning/${warning.code}`, text.issue.warning(name), warning.message);
    }
    const update = info?.update;
    if (update && (update.state === "refused" || update.state === "failed")) {
      add("warning", "update", text.issue.update(name, update.version), update.message ?? "");
    }
  }
  // Most severe first; the sort keeps the order of the environments otherwise.
  return issues.sort((a, b) => Number(b.severity === "danger") - Number(a.severity === "danger"));
}

/** The `dev` environments whose runs go to this one. */
export function feeders(environments: EnvironmentSnapshot[], runner: string): EnvironmentSnapshot[] {
  return environments.filter((e) => e.info?.runner === runner);
}

export interface Project {
  /** `[<group>/]<project>`: the same project on every environment. */
  id: string;
  group: string | null;
  clones: { environment: EnvironmentSnapshot & { name: string }; repository: Repository }[];
  workspaces: { environment: EnvironmentSnapshot & { name: string }; workspace: Workspace }[];
}

/** The projects of every environment, from their repositories and workspaces. */
export function projects(environments: EnvironmentSnapshot[]): Project[] {
  const found = new Map<string, Project>();
  const project = (id: string) => {
    let known = found.get(id);
    if (!known) {
      const slash = id.indexOf("/");
      known = { id, group: slash < 0 ? null : id.slice(0, slash), clones: [], workspaces: [] };
      found.set(id, known);
    }
    return known;
  };
  for (const environment of environments) {
    if (environment.name === null) continue;
    const named = environment as EnvironmentSnapshot & { name: string };
    for (const repository of environment.repositories ?? []) {
      project(repository.project).clones.push({ environment: named, repository });
    }
    for (const workspace of environment.workspaces ?? []) {
      project(workspace.project).workspaces.push({ environment: named, workspace });
    }
  }
  return [...found.values()].sort((a, b) => a.id.localeCompare(b.id));
}

/** Named environments that run workspaces but never said which repositories they hold. */
export function unreadRepositories(environments: EnvironmentSnapshot[]): string[] {
  return environments
    .filter((e) => e.name !== null && hasRole(e, "dev") && !e.repositories)
    .map(environmentName);
}
