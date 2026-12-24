import derived from "./derived.json";
import fake from "./fake.json";
import type {
  Activity,
  Collected,
  Configuration,
  ContainerUsage,
  EnvironmentSnapshot,
  History,
  Issue,
  JournalLine,
  LogEntry,
  NewTask,
  Orchestrator,
  ProjectGroup,
  Reading,
  Route,
  Run,
  Settings,
  Task,
  TaskState,
  TrackedTask,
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
  /** The orchestrator processes, one per environment that hosts one. */
  orchestrators(): Promise<Orchestrator[]>;
  /** `task.list` and `task.show` of every orchestrator that answers. */
  tasks(): Promise<Collected<TrackedTask>>;
  /** `event.list`, newest first. */
  activity(): Promise<Collected<Activity>>;
  /** `journal.export` of every environment that answers, newest first. */
  journal(): Promise<Collected<JournalLine>>;
  configuration(): Promise<Configuration>;
  /** What is not given is kept. */
  saveConfiguration(change: Partial<Settings>): Promise<Configuration>;
  /** `provider.list` with `test: true`: the providers' own test commands run. */
  testProviders(): Promise<Configuration>;
  // Actions. Each answers once done and fails with the code of the refusal. None is possible on
  // an environment that cannot be reached.
  /** `workspace.down`, never with `force`. */
  workspaceDown(environment: string, slug: string): Promise<void>;
  /** `environment.check`. */
  checkEnvironment(environment: string): Promise<void>;
  stopTask(orchestrator: string, task: string): Promise<void>;
  retryTask(orchestrator: string, task: string): Promise<void>;
  approveTask(orchestrator: string, task: string): Promise<void>;
  /** `task.create`. Answers with the identifier of the task. */
  createTask(task: NewTask): Promise<string>;
  /** Export on `from`, import and assign on `to`, release on `from`. */
  moveProject(project: string, from: string, to: string): Promise<void>;
  markRead(ids: string[]): Promise<void>;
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
  orchestrators: Orchestrator[];
  tasks: TrackedTask[];
  activity: Activity[];
  journal: JournalLine[];
  configuration: Configuration;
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
  // A copy: the actions change it.
  const all = structuredClone({ ...defaults, ...data });
  const { environments, runs, worktrees, routes, containers, logs } = all;
  const read = new Set<string>();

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

  let configuration = structuredClone(all.configuration);
  const silent = () => environments.filter((e) => e.status !== "ok" && e.name !== null);
  /** What the answering environments hold; the others are named. */
  function collected<T>(items: T[], from: (item: T) => string): Collected<T> {
    const missing = silent().map((e) => e.name!);
    return { items: items.filter((i) => !missing.includes(from(i))), missing };
  }

  /** Whether what the fake core computed still holds after the actions. */
  function holds(issue: Issue): boolean {
    const environment = environments.find((e) => e.name === issue.environment);
    if (issue.type === "workspace-failed" || issue.type === "workspace-containers") {
      return environment?.workspaces?.some((w) => w.slug === issue.slug) ?? false;
    }
    if (issue.type === "task-failed" || issue.type === "task-approval" || issue.type === "task-review") {
      const state = { "task-failed": "failed", "task-approval": "waiting", "task-review": "review" }[issue.type];
      return all.tasks.some(
        (t) => t.orchestrator === issue.environment && t.task.id === issue.task && t.task.state === state,
      );
    }
    if (issue.type === "cpu" || issue.type === "memory") {
      return issue.value >= configuration.thresholds[issue.type];
    }
    return true;
  }

  /** An orchestrator that answers and runs: what changes something needs it. */
  function orchestrator(name: string) {
    reachable(name);
    const found = all.orchestrators.find((o) => o.environment === name);
    if (found?.state !== "running") throw new Error("unreachable");
    return found;
  }

  async function act(name: string, change: (environment: EnvironmentSnapshot) => void): Promise<void> {
    change(reachable(name));
  }

  function changeTask(orchestrator: string, id: string, from: TaskState[], change: Partial<Task>) {
    return act(orchestrator, () => {
      const found = all.tasks.find((t) => t.orchestrator === orchestrator && t.task.id === id);
      if (!found) throw new Error("unknown_task");
      if (!from.includes(found.task.state)) throw new Error("invalid_state");
      Object.assign(found.task, change);
    });
  }

  return {
    workspaceDown: (name, slug) =>
      act(name, (environment) => {
        const worktree = worktrees[name]?.find((t) => t.workspace === slug);
        if (worktree && worktree.dirty_files !== 0) throw new Error("worktree_dirty");
        const left = environment.workspaces?.filter((w) => w.slug !== slug);
        if (!left || left.length === environment.workspaces!.length) throw new Error("unknown_workspace");
        environment.workspaces = left;
      }),
    checkEnvironment: (name) => act(name, () => {}),
    stopTask: (orchestrator, task) =>
      changeTask(orchestrator, task, ["waiting", "running", "review"], {
        state: "failed",
        waiting_reason: null,
        error: "stopped",
      }),
    retryTask: (orchestrator, task) =>
      changeTask(orchestrator, task, ["failed"], { state: "waiting", error: null }),
    approveTask: (orchestrator, task) =>
      changeTask(orchestrator, task, ["waiting"], { waiting_reason: null }),
    createTask: ({ orchestrator: on, ...given }) =>
      answer(() => {
        if (!orchestrator(on).projects.includes(given.project)) {
          throw new Error("project_not_assigned");
        }
        const id = `t-${all.tasks.length + 1}`;
        const task: Task = {
          id,
          language: null,
          environment: "automatic",
          ...given,
          lane: "agent",
          state: "waiting",
          // The top level of the matrix waits for the operator.
          waiting_reason: given.level >= 5 ? "approval" : null,
          error: null,
          model: null,
          branch: null,
          workspace: null,
          created_at: new Date().toISOString(),
          started_at: null,
          progress: { percent: 0, done: [], current: null },
          log: [],
          result: null,
          attempts: [],
          pull_request: null,
          card: null,
          review: null,
        };
        all.tasks.push({ orchestrator: on, task });
        return id;
      }),
    moveProject: (project, from, to) =>
      answer(() => {
        const old = orchestrator(from);
        const next = orchestrator(to);
        if (!old.projects.includes(project)) throw new Error("project_not_assigned");
        if (next.projects.includes(project)) throw new Error("project_already_assigned");
        old.projects = old.projects.filter((p) => p !== project);
        next.projects = [...next.projects, project].sort();
        for (const tracked of all.tasks) {
          if (tracked.orchestrator !== from || tracked.task.project !== project) continue;
          tracked.orchestrator = to;
          // Its session is stopped: it waits again.
          if (tracked.task.state === "running") tracked.task.state = "waiting";
        }
      }),
    testProviders: () =>
      answer(() => {
        for (const one of configuration.providers) {
          const on = environments.find((e) => e.name === one.environment);
          if (on?.status === "ok") one.responds = one.configured;
        }
        return configuration;
      }),
    markRead: (ids) => answer(() => void ids.forEach((id) => read.add(id))),
    orchestrators: () => answer(() => all.orchestrators),
    tasks: () => answer(() => collected(all.tasks, (t) => t.orchestrator)),
    // The events were read before an environment fell silent: all are kept.
    activity: () => answer(() => ({ items: all.activity, missing: [] })),
    journal: () => answer(() => collected(all.journal, (l) => l.environment)),
    configuration: () => answer(() => configuration),
    saveConfiguration: (change) => answer(() => (configuration = { ...configuration, ...change })),
    listEnvironments: () => answer(() => environments),
    attention: () =>
      answer(() =>
        all.attention.filter(holds).map((i) => ({
          ...i,
          ...(i.type === "cpu" || i.type === "memory"
            ? { threshold: configuration.thresholds[i.type] }
            : {}),
          read: read.has(i.id),
        })),
      ),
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
