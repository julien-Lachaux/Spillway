// What each installed program is next to the client and to the newest release.
import type { EnvironmentSnapshot, EnvironmentStatus, Orchestrator } from "./data/types";
import { atLeast, environmentName } from "./model";
import { text } from "./strings";

export interface VersionRow {
  program: string;
  place: string;
  installed: string | null;
  state: "current" | "different" | "incompatible" | "unknown" | "behindClient" | "behindLatest";
  /** The environment the program is on; `null` for the client. */
  environment: string | null;
  /** Its environment can be asked to take the client's version. */
  updatable: boolean;
}

/** `false` when the versions cannot be compared: nothing is offered then. */
const older = (version: string, than: string) => atLeast(version, than) === false;

function stateOf(
  status: EnvironmentStatus | undefined,
  version: string | null,
  client: string,
  latest: string | null,
): VersionRow["state"] {
  if (status === "incompatible") return "incompatible";
  if (status !== "ok" || version === null) return "unknown";
  if (older(version, client)) return "behindClient";
  if (latest !== null && older(version, latest)) return "behindLatest";
  return version === client ? "current" : "different";
}

export function versionRows(
  client: string,
  latest: string | null,
  environments: EnvironmentSnapshot[],
  orchestrators: Orchestrator[],
): VersionRow[] {
  const rows: VersionRow[] = [
    {
      program: text.clientName,
      place: text.workstation,
      installed: client,
      state: latest !== null && older(client, latest) ? "behindLatest" : "current",
      environment: null,
      updatable: false,
    },
  ];
  for (const e of environments) {
    const state = stateOf(e.status, e.version, client, latest);
    rows.push({
      program: "spillway-env",
      place: environmentName(e),
      installed: e.version,
      state,
      environment: e.name,
      updatable: state === "behindClient" && e.name !== null,
    });
  }
  for (const o of orchestrators) {
    if (o.version === null) continue;
    const status = environments.find((e) => e.name === o.environment)?.status;
    rows.push({
      program: "spillway-orchestrator",
      place: o.environment === "local" ? text.workstation : o.environment,
      installed: o.version,
      state: stateOf(status, o.version, client, latest),
      environment: o.environment,
      // Its environment updates it with `spillway-env`.
      updatable: false,
    });
  }
  return rows;
}

/**
 * Who "update all" asks, and who it cannot. The workstation comes last: its update replaces the
 * programs the other calls go through.
 */
export function updateTargets(latest: string | null, environments: EnvironmentSnapshot[]) {
  const targets: { name: string; local: boolean }[] = [];
  const left: string[] = [];
  for (const e of environments) {
    if (e.status !== "ok" || e.name === null || e.version === null) left.push(environmentName(e));
    else if (latest !== null && older(e.version, latest)) {
      targets.push({ name: e.name, local: e.info?.kind === "local" });
    }
  }
  targets.sort((a, b) => Number(a.local) - Number(b.local));
  return { targets: targets.map((t) => t.name), left };
}
