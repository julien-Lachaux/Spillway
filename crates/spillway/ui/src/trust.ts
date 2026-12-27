// Where the agents of a repository may run without isolation, from what each environment said of its
// clones last. The environment alone decides.
import type { EnvironmentSnapshot, Isolation, Repository, TrackedTask, TrustedRepository } from "./data/types";
import { hasRole, shortName, type Named, type Project } from "./model";

export type Mode = Isolation | "unknown" | null;
export interface Place {
  environment: Named;
  repository: Repository;
}

/** `github.com/owner/repo`, as the list of an environment writes it. */
export function identityOf(repository: Repository): string {
  return repository.forge + repository.remote.slice(repository.remote.indexOf("/"));
}

export function isIsolated(mode: Mode): boolean {
  return mode === "sandbox" || mode === "container";
}

/** `null`: the environment is too old to tell. */
export function isTrusted(repository: Repository): boolean | null {
  return repository.isolation_required ? repository.isolation_required !== "always" : null;
}

export function asked({ repository }: Place, mode: Mode): TrustedRepository {
  return { repository: identityOf(repository), project: repository.project, trusted: isTrusted(repository) === true, mode };
}

/** The clones of a project where agents run. */
export function placesOf(project: Project): Place[] {
  return project.clones.filter(({ environment }) => hasRole(environment, "dev"));
}

/** Where no agent of the project can start now. */
export function refusedAt(places: Place[], mode: Mode): Place[] {
  if (mode !== "standard") return [];
  return places.filter((p) => p.environment.status === "ok" && isTrusted(p.repository) === false);
}

/**
 * The clone the orchestrator names when a task waits because its agents must be isolated: the last
 * line of its log is then `<environment>: <why>`, and tells to set `agents.isolation`. Other waits
 * for the operator, as a command to approve, name an environment too, without that setting.
 * `null`: it waits for something else, or the clone cannot be told.
 */
export function isolationPlace({ task }: TrackedTask, environments: EnvironmentSnapshot[]): Place | null {
  if (task.state !== "waiting" || task.waiting_reason !== "operator") return null;
  const said = task.log.at(-1)?.message ?? "";
  if (!said.includes("agents.isolation")) return null;
  const environment = environments.find((e): e is Named => !!e.name && said.startsWith(`${e.name}: `));
  const clones = environment?.repositories?.filter((r) => shortName(r.project) === shortName(task.project));
  return environment && clones?.length === 1 ? { environment, repository: clones[0]! } : null;
}
