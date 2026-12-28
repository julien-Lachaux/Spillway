// What the workstation says of itself between two readings of everything.
import type { Collected, Configuration, EnvironmentSnapshot, LocalNow, Orchestrator, TrackedTask, Workspace } from "./data/types";

const LOCAL = "local";

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** The parts of the lists shown that the workstation says otherwise. */
export interface Newer {
  tasks?: Collected<TrackedTask>;
  orchestrators?: Orchestrator[];
  /** More than the progress of a task: what is worked out from it is to be read again. */
  moved: boolean;
}

export function newer(
  now: LocalNow,
  shown: { environments: EnvironmentSnapshot[]; tasks: Collected<TrackedTask>; orchestrators: Orchestrator[] | null },
): Newer {
  const found: Newer = { moved: false };
  const { tasks, orchestrator, workspaces } = now;

  const isLocal = (t: TrackedTask) => t.orchestrator === LOCAL;
  const before = shown.tasks.items.filter(isLocal);
  if (tasks && !same(tasks, before)) {
    // Its place among the others is kept.
    const at = Math.max(0, shown.tasks.items.findIndex(isLocal));
    const items = shown.tasks.items.filter((t) => !isLocal(t));
    items.splice(at, 0, ...tasks);
    found.tasks = { ...shown.tasks, items };
    const states = (list: TrackedTask[]) => list.map(({ task }) => [task.id, task.state, task.waiting_reason]);
    found.moved = !same(states(tasks), states(before));
  }

  const process = shown.orchestrators?.find((o) => o.environment === LOCAL);
  if (orchestrator && process && !same(orchestrator, process)) {
    found.orchestrators = shown.orchestrators!.map((o) => (o === process ? orchestrator : o));
    found.moved = true;
  }

  const local = shown.environments.find((e) => e.name === LOCAL);
  // Not the warnings nor the containers: they may differ at each reading.
  const starts = (list: Workspace[]) => list.map(({ slug, state, step }) => [slug, state, step]);
  if (workspaces && local?.workspaces && !same(starts(workspaces), starts(local.workspaces))) found.moved = true;
  return found;
}

/** The settings read again: a provider that did not change keeps the result of its last test. */
export function renewed(before: Configuration | null, next: Configuration): Configuration {
  if (!before) return next;
  const providers = next.providers.map((one) => {
    const known = before.providers.find(
      (p) => p.provider === one.provider && p.environment === one.environment && p.configured === one.configured,
    );
    return { ...one, responds: one.responds ?? known?.responds ?? null };
  });
  const all = { ...next, providers };
  return same(all, before) ? before : all;
}
