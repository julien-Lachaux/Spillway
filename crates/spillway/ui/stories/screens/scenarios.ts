// The five situations of the validated mockup, cut out of the fake data of the view: one source for
// both, so that a change of the contract types reaches the stories too.
import type { FakeData } from "../../src/data/client";
import derived from "../../src/data/derived.json";
import fake from "../../src/data/fake.json";

export type Scenario = "normal" | "unreachable" | "incompatible" | "empty" | "first";

const all = { ...fake, ...derived } as unknown as FakeData;

/** The workstation and a server that answer; then one that no longer does, or speaks another contract. */
const shown: Record<Scenario, string[]> = {
  normal: ["local", "dev-server-1"],
  unreachable: ["local", "dev-server-1", "dev-server-2"],
  incompatible: ["local", "dev-server-1", "dev-server-3"],
  empty: ["local"],
  first: ["local"],
};

/** What the data says of some environments only. */
export function only(names: string[]): Partial<FakeData> {
  const known = (name: string | null) => name !== null && names.includes(name);
  return {
    environments: all.environments.filter((e) => known(e.name)),
    attention: all.attention.filter((issue) => known(issue.environment)),
    notices: all.notices.filter((notice) => known(notice.environment)),
    activity: all.activity.filter((one) => known(one.environment)),
    journal: all.journal.filter((line) => known(line.environment)),
    approvals: all.approvals.filter((one) => known(one.environment)),
    orchestrators: all.orchestrators.filter((one) => known(one.environment)),
    tasks: all.tasks.filter((one) => known(one.orchestrator)),
    rules: all.rules.filter((one) => known(one.orchestrator)),
    groups: all.groups.map((group) => ({
      ...group,
      places: group.places.filter((place) => known(place.environment)),
    })),
    projects: all.projects
      .map((project) => ({
        ...project,
        clones: project.clones.filter((clone) => known(clone.environment)),
        workspaces: project.workspaces.filter((one) => known(one.environment)),
      }))
      .filter((project) => project.clones.length > 0),
    configuration: {
      ...all.configuration,
      providers: all.configuration.providers.filter((one) => known(one.environment)),
    },
    github: "octo-example",
  };
}

/** A workstation where nothing was created yet. */
function nothing(closed: boolean): Partial<FakeData> {
  const found = only(["local"]);
  return {
    ...found,
    environments: found.environments!.map((e) => ({
      ...e,
      repositories: [],
      groups: [],
      workspaces: [],
      approvals: [],
    })),
    attention: [],
    notices: [],
    activity: [],
    journal: [],
    approvals: [],
    tasks: [],
    rules: [],
    groups: [],
    projects: [],
    orchestrators: found.orchestrators!.map((one) => ({ ...one, projects: [], stopped: [] })),
    configuration: { ...found.configuration!, welcome: { closed, skipped: [] } },
    github: closed ? "octo-example" : null,
  };
}

/** A workstation without its own `spillway-env`, as on Windows, beside a server. */
export function withoutLocal(): Partial<FakeData> {
  const found = only(["local", "dev-server-1"]);
  const elsewhere = <T extends { environment: string }>(list?: T[]) => list?.filter((one) => one.environment !== "local");
  return {
    ...found,
    environments: found.environments!.map((e) =>
      e.name === "local"
        ? {
            ...e,
            status: "absent",
            reason: "spillway-env is not on this workstation",
            code: "not_installed",
            version: null,
            last_contact: null,
            info: null,
            stats: null,
            checks: null,
            repositories: null,
            groups: null,
            workspaces: null,
            approvals: null,
          }
        : e,
    ),
    attention: elsewhere(found.attention),
  };
}

/** The same data, with the orchestrator of the workstation as given: `null` when it never ran. */
export function withOrchestrator(change: Partial<FakeData["orchestrators"][number]> | null): Partial<FakeData> {
  const [own, ...others] = only(shown.normal).orchestrators!;
  return { orchestrators: change === null ? others : [{ ...own!, ...change }, ...others] };
}

export function scenario(name: Scenario): Partial<FakeData> {
  if (name === "empty") return nothing(true);
  if (name === "first") return nothing(false);
  return only(shown[name]);
}
