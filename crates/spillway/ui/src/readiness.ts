// What a project needs before one of its tasks can start, from what was already read. The
// orchestrator still decides: this only leads to the step that is missing.
import type { Configuration, ModelMatrix, Orchestrator } from "./data/types";
import { modelsOf, topOf } from "./matrix";
import { hasRole, managedName, type Project } from "./model";
import { isIsolated, isTrusted, placesOf, type Mode, type Place } from "./trust";

/** `note`: does not stop a task from starting, but must be known. */
export type ReadyState = "done" | "todo" | "unknown" | "note";
export type ReadyStep = "orchestrator" | "assigned" | "matrix" | "provider" | "agents" | "runner";

export interface Readiness {
  /** The environment of the orchestrator that has the project, or would be given it. */
  on: string;
  /** The project was stopped alone in its orchestrator. */
  stopped: boolean;
  steps: { id: ReadyStep; state: ReadyState }[];
}

/** An environment that can hand its tests to a runner. */
const runs = ({ environment }: Place) => !!environment.info?.runner || hasRole(environment, "runner");

/** Whether no environment of the project has a runner. One that was never read is not judged. */
export function lacksRunner(places: Place[]): boolean {
  return places.length > 0 && places.every((p) => p.environment.info && !runs(p));
}

/** Whether this workstation then runs the tests of the project itself, in a container. */
export const testsHere = (places: Place[]): boolean => lacksRunner(places) && places.some((p) => p.environment.name === "local");

export function readinessOf(
  project: Project,
  given: {
    /** `null`: they could not be read. */
    orchestrators: Orchestrator[] | null;
    configuration: Configuration | null;
    /** `undefined` while it is read, `null` when none can be used. */
    matrix: ModelMatrix | null | undefined;
    mode: Mode;
  },
): Readiness {
  const all = given.orchestrators;
  const managing = all?.find((o) => managedName(o, project.id));
  const on = managing?.environment ?? (given.configuration?.defaults?.orchestrator || "local");
  const state = all?.find((o) => o.environment === on)?.state ?? (all ? "stopped" : "unknown");
  const stopped = managing?.stopped.includes(managedName(managing, project.id)!) ?? false;

  const places = placesOf(project);
  const names = places.map((p) => p.environment.name);
  const providers = given.configuration?.providers.filter((p) => names.includes(p.environment)) ?? [];
  const answering = places.filter((p) => p.environment.status === "ok");

  const judged = (known: boolean, ready: boolean): ReadyState => (known ? (ready ? "done" : "todo") : "unknown");
  const steps: Readiness["steps"] = [
    { id: "orchestrator", state: judged(state !== "unknown", state === "running") },
    { id: "assigned", state: judged(all !== null, !!managing && !stopped) },
    { id: "matrix", state: judged(on === "local" && given.matrix !== undefined, given.matrix !== null) },
    { id: "provider", state: judged(providers.length > 0, providers.some((p) => p.configured)) },
    {
      id: "agents",
      state: isIsolated(given.mode)
        ? "done"
        : answering.some((p) => isTrusted(p.repository) === true)
          ? "done"
          : judged(given.mode === "standard" && answering.length > 0 && answering.every((p) => isTrusted(p.repository) === false), false),
    },
  ];
  if (lacksRunner(places)) steps.push({ id: "runner", state: "note" });
  return { on, stopped, steps };
}

export const isMissing = ({ steps }: Readiness): boolean => steps.some((s) => s.state === "todo");

/**
 * The level a task really runs at: the first, from the one asked, with a model whose provider is
 * configured. The level asked when no provider is known.
 */
export function levelReached(
  matrix: ModelMatrix,
  level: number,
  project: string,
  providers: Configuration["providers"],
): number {
  const usable = new Set(providers.filter((p) => p.configured).map((p) => p.provider));
  if (usable.size === 0) return level;
  for (let at = level; at <= topOf(matrix); at++) {
    if (modelsOf(matrix, at, project).some((m) => !m.excluded && usable.has(m.provider))) return at;
  }
  return level;
}

/** Whether every environment that would take a task of the highest level refuses it without isolation. */
export function refusesTop(places: Place[], mode: Mode): boolean {
  const required = places.filter((p) => p.environment.status === "ok").map((p) => p.repository.isolation_required);
  return mode === "standard" && required.includes("top_level") && required.every((r) => r === "top_level" || r === "always");
}
