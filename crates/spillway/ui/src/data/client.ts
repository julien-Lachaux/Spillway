import derived from "./derived.json";
import fake from "./fake.json";
import type {
  ContainerUsage,
  EnvironmentSnapshot,
  History,
  Issue,
  LogEntry,
  ProjectGroup,
  Reading,
  Route,
  Run,
  Worktree,
} from "./types";

/**
 * Where the view gets its data. The view never reaches SSH or the database: in the
 * application, an implementation will call the Rust core. A call for an environment that
 * cannot be reached fails, except for runs and worktrees, which answer with what was read
 * last and when.
 */
export interface DataClient {
  listEnvironments(): Promise<EnvironmentSnapshot[]>;
  /** What needs attention, computed by the core, the most severe first. */
  attention(): Promise<Issue[]>;
  /** The projects of every environment, grouped by the core. */
  projects(): Promise<ProjectGroup[]>;
  /** `environment.history`, cached in memory by the core. */
  history(environment: string, from: string, to: string, step: number): Promise<History>;
  /** `run.list`, asked to a runner. */
  listRuns(environment: string): Promise<Reading<Run>>;
  /** `worktree.list`. */
  listWorktrees(environment: string): Promise<Reading<Worktree>>;
  /** `route.list`, without probing. */
  listRoutes(environment: string): Promise<Route[]>;
  /** `workspace.stats`. */
  containers(environment: string, slug: string): Promise<ContainerUsage[]>;
  /** `workspace.logs`, its default of 200 lines. */
  logs(environment: string, slug: string): Promise<LogEntry[]>;
}

export interface FakeData {
  environments: EnvironmentSnapshot[];
  /** What the core computes from `environments`: a Rust test keeps them in step. */
  attention: Issue[];
  projects: ProjectGroup[];
  runs: Record<string, Run[]>;
  worktrees: Record<string, Worktree[]>;
  routes: Record<string, Route[]>;
  /** By workspace slug. */
  containers: Record<string, ContainerUsage[]>;
  logs: Record<string, LogEntry[]>;
}

const defaults = { ...fake, ...derived } as unknown as FakeData;

/** A made-up curve that ends on the last sample, with one gap. */
function curve(end: EnvironmentSnapshot, from: string, to: string, step: number): History {
  const stats = end.stats!;
  const points: History["points"] = [];
  const first = Date.parse(from);
  const count = Math.floor((Date.parse(to) - first) / (step * 1000));
  for (let i = 0; i <= count; i++) {
    if (i === Math.floor(count / 3)) continue;
    const wave = Math.round(Math.sin((count - i) * 0.9) * 6);
    const cpu = Math.min(100, Math.max(0, stats.cpu_percent + wave));
    const memory = Math.max(0, stats.mem_used_bytes + wave * 2 ** 24);
    points.push({
      time: new Date(first + i * step * 1000).toISOString(),
      cpu_percent_mean: cpu,
      cpu_percent_max: cpu,
      mem_used_bytes_mean: memory,
      mem_used_bytes_max: memory,
    });
  }
  return { from, to, step, points };
}

/** Fake data. A Rust test checks that it still matches the contract types. */
export function fakeClient(data: Partial<FakeData> = {}): DataClient {
  const all = { ...defaults, ...data };
  const { environments, runs, worktrees, routes, containers, logs } = all;

  function reachable(name: string): EnvironmentSnapshot {
    const found = environments.find((e) => e.name === name);
    if (found?.status !== "ok") throw new Error(`cannot reach ${name}`);
    return found;
  }

  /** What a silent environment said last, when something is held. */
  function reading<T>(name: string, lists: Record<string, T[]>): Reading<T> {
    const found = environments.find((e) => e.name === name);
    if (found?.status === "ok") return { items: lists[name] ?? [], observed_at: null };
    const items = lists[name];
    if (!items || !found?.last_contact) throw new Error(`cannot reach ${name}`);
    return { items, observed_at: found.last_contact };
  }

  async function answer<T>(value: () => T): Promise<T> {
    return structuredClone(value());
  }

  return {
    listEnvironments: () => answer(() => environments),
    attention: () => answer(() => all.attention),
    projects: () => answer(() => all.projects),
    history: (name, from, to, step) =>
      answer(() => {
        const environment = reachable(name);
        return environment.stats
          ? curve(environment, from, to, step)
          : { from, to, step, points: [] };
      }),
    listRuns: (name) => answer(() => reading(name, runs)),
    listWorktrees: (name) => answer(() => reading(name, worktrees)),
    listRoutes: (name) => answer(() => (reachable(name), routes[name] ?? [])),
    containers: (name, slug) => answer(() => (reachable(name), containers[slug] ?? [])),
    logs: (name, slug) => answer(() => (reachable(name), logs[slug] ?? [])),
  };
}
