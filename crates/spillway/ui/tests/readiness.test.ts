import { describe, expect, it } from "vitest";

import { fakeClient } from "../src/data/client";
import { linked } from "../src/model";
import { isMissing, lacksRunner, levelReached, readinessOf, refusesTop, testsHere } from "../src/readiness";
import { placesOf } from "../src/trust";

const client = fakeClient();
const [environments, orchestrators, configuration, matrix, groups] = await Promise.all([
  client.listEnvironments(),
  client.orchestrators(),
  client.configuration(),
  client.modelMatrix(),
  client.projects(),
]);
const project = linked(groups.find((p) => p.id === "demo-site")!, environments);
const [local, remote] = orchestrators;

function states(change: Partial<Parameters<typeof readinessOf>[1]> = {}) {
  const ready = readinessOf(project, { orchestrators, configuration, matrix, mode: "sandbox", ...change });
  return { ...ready, ...Object.fromEntries(ready.steps.map((s) => [s.id, s.state])) } as Record<string, unknown>;
}

describe("what a project needs before a task", () => {
  it("has nothing missing once everything is there", () => {
    expect(isMissing(readinessOf(project, { orchestrators, configuration, matrix, mode: "sandbox" }))).toBe(false);
  });

  it("asks for the orchestrator of the workstation, then for the project to be given to it", () => {
    expect(states({ orchestrators: [] })).toMatchObject({ on: "local", orchestrator: "todo", assigned: "todo" });
    expect(states({ orchestrators: [{ ...local!, projects: [] }] })).toMatchObject({ orchestrator: "done", assigned: "todo" });
    expect(states({ orchestrators: [{ ...local!, state: "stopped" }] })).toMatchObject({ orchestrator: "todo", assigned: "done" });
    expect(states({ orchestrators: [{ ...local!, stopped: ["demo-site"] }] })).toMatchObject({ stopped: true, assigned: "todo" });
  });

  it("does not say that something is missing when it was not read", () => {
    expect(states({ orchestrators: null, configuration: null, matrix: undefined, mode: null })).toMatchObject({
      orchestrator: "unknown",
      assigned: "unknown",
      matrix: "unknown",
      provider: "unknown",
    });
    expect(states({ orchestrators: [{ ...local!, state: "unknown" }] })).toMatchObject({ orchestrator: "unknown" });
  });

  it("looks at the orchestrator chosen for new projects, whose matrix is not read here", () => {
    const defaults = { orchestrator: "dev-server-1", execution: "" };
    const asked = { orchestrators: [remote!], configuration: { ...configuration, defaults }, matrix: null };
    expect(states(asked)).toMatchObject({ on: "dev-server-1", orchestrator: "done", assigned: "todo", matrix: "unknown" });
  });

  it("wants a usable matrix, a configured provider and agents that may run", () => {
    expect(states({ matrix: null })).toMatchObject({ matrix: "todo" });
    const providers = configuration.providers.map((p) => ({ ...p, configured: false }));
    expect(states({ configuration: { ...configuration, providers } })).toMatchObject({ provider: "todo" });
    const distrusted = { ...project, clones: project.clones.map((c) => ({ ...c, repository: { ...c.repository, isolation_required: "always" as const } })) };
    const agents = (mode: "standard" | "container" | null) =>
      readinessOf(distrusted, { orchestrators, configuration, matrix, mode }).steps.find((s) => s.id === "agents")!.state;
    expect([agents("standard"), agents("container"), agents(null)]).toEqual(["todo", "done", "unknown"]);
  });
});

describe("a runner", () => {
  it("is missing only when every environment was read and has none", () => {
    const [place] = placesOf(project).filter((p) => p.environment.name === "local");
    expect(lacksRunner([])).toBe(false);
    expect(lacksRunner([place!])).toBe(true);
    // The workstation then runs the tests itself; a server does not.
    expect(testsHere([place!])).toBe(true);
    expect(testsHere([{ ...place!, environment: { ...place!.environment, name: "dev-server-1" } }])).toBe(false);
    const attached = { ...place!, environment: { ...place!.environment, info: { ...place!.environment.info!, runner: "dev-server-1" } } };
    expect(lacksRunner([place!, attached])).toBe(false);
    expect(testsHere([place!, attached])).toBe(false);
    expect(lacksRunner([{ ...place!, environment: { ...place!.environment, info: null } }])).toBe(false);
  });
});

describe("the highest level", () => {
  const model = { lane: "agent" as const, access: "free" as const, validation: false, private_code: true };
  const small = {
    ...matrix,
    levels: [1, 2, 3].map((number) => ({ number, meaning: "" })),
    models: [
      { ...model, level: 1, id: "a", provider: "one" },
      { ...model, level: 2, id: "b", provider: "two", private_code: false },
      { ...model, level: 3, id: "c", provider: "two" },
    ],
    public_projects: ["open"],
  };
  const on = (provider: string, configured = true) => ({ provider, environment: "local", configured, responds: null });

  it("is reached when no model below has a configured provider", () => {
    expect(levelReached(small, 1, "demo", [on("one")])).toBe(1);
    expect(levelReached(small, 1, "demo", [on("two")])).toBe(3);
    expect(levelReached(small, 1, "open", [on("two")])).toBe(2);
    expect(levelReached(small, 1, "demo", [on("two", false)])).toBe(1);
  });

  it("is refused in the standard mode where the machine is shared, even for a trusted repository", () => {
    const [place] = placesOf(project).filter((p) => p.environment.status === "ok");
    const at = (isolation_required: "never" | "top_level" | "always") => ({ ...place!, repository: { ...place!.repository, isolation_required } });
    expect(refusesTop([at("top_level")], "standard")).toBe(true);
    expect(refusesTop([at("top_level")], "sandbox")).toBe(false);
    expect(refusesTop([at("top_level"), at("never")], "standard")).toBe(false);
    // Never trusted: no task runs, whatever its level. Another step says so.
    expect(refusesTop([at("always")], "standard")).toBe(false);
  });
});
