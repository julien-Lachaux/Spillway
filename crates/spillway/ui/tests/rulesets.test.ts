import { describe, expect, it } from "vitest";

import settings from "../src/data/github.json";
import type { EnvironmentSnapshot, KeyState, RepositorySettings, Ruleset } from "../src/data/types";
import type { Project } from "../src/model";
import { keysState, repositoriesOf, stepsOf, type CloneKey } from "../src/repository";
import { difference, isCompared, needsFix, rulesTemplate, shownPoints, summary, worstFirst } from "../src/rulesets";

const all = structuredClone(settings) as unknown as Record<string, RepositorySettings>;
const site = all["acme/demo-site"]!;
const rule = (state: Ruleset["state"]) => site.rules.find((r) => r.state === state)!;

describe("the rulesets of a repository", () => {
  it("come the worst first, whatever the order they were read in", () => {
    expect(worstFirst(site.rules).map((r) => r.state)).toEqual(["off", "missing", "gap", "extra", "ok"]);
    expect(worstFirst([...site.rules].reverse()).map((r) => r.state)).toEqual(["off", "missing", "gap", "extra", "ok"]);
    expect(site.rules[0]!.state).toBe("ok");
  });

  it("are to correct when they protect less than expected, not when they come on top", () => {
    expect(site.rules.filter(needsFix).map((r) => r.state)).toEqual(["gap", "off", "missing"]);
  });

  it("say each difference in words", () => {
    expect(summary(rule("gap"))).toEqual([
      "Active, mais différente de l'attendu.",
      "Branches visées : manque develop.",
      "Revues exigées par Spillway : manque spillway/review-security.",
    ]);
    expect(summary(rule("ok"))).toEqual(["Active et identique à l'attendu."]);
    expect(summary({ ...rule("ok"), inherited: true })).toHaveLength(2);
  });

  it("are not called compliant when GitHub cannot be read", () => {
    const said = summary(rule("ok"), true).join(" ");
    expect(said).toContain("n'a pas pu lire GitHub");
    expect(said).toContain("À la dernière lecture : conforme.");
  });

  it("name what is missing and what is in excess", () => {
    const point = (expected: string[], actual: string[]) => difference({ field: "covers", expected, actual, same: false });
    expect(point(["a", "b"], ["b", "c"])).toBe("manque a ; en trop c");
    expect(point([], ["c"])).toBe("en trop c");
    expect(difference({ field: "approvals", expected: 2, actual: null, same: false })).toBe("Aucun au lieu de 2");
  });

  it("show no target for a rule that is on one side only", () => {
    expect(shownPoints(rule("missing")).map((p) => p.field)).not.toContain("target");
    const moved = { field: "target", expected: "tag", actual: "branch", same: false };
    expect(shownPoints({ ...rule("gap"), points: [moved] })).toEqual([moved]);
  });

  it("prove something only when both sides were read", () => {
    expect(isCompared(site)).toBe(true);
    expect(isCompared({ ...site, rulesets: "refused" })).toBe(false);
    expect(isCompared({ ...site, definition: "invalid" })).toBe(false);
    expect(isCompared(all["acme/demo-lib"]!)).toBe(false);
  });

  it("start from a template that quotes the name of the branch", () => {
    expect(rulesTemplate('a"b')).toContain('branches = ["a\\"b"]');
    expect(rulesTemplate("main")).toContain("reviews = true");
  });
});

describe("the settings of a repository", () => {
  const keys = (...states: (KeyState | null)[]): CloneKey[] =>
    states.map((state, n) => ({ environment: `dev-${n}`, project: "demo", state }));
  const states = (...given: Parameters<typeof stepsOf>) => Object.fromEntries(stepsOf(...given).map((s) => [s.id, s.state]));

  it("judges the keys on the environments that answer", () => {
    expect(keysState(keys("active", null))).toBe("done");
    expect(keysState(keys("active", "revoked"))).toBe("todo");
    expect(keysState(keys("active", "unknown"))).toBe("unknown");
    expect(keysState(keys(null))).toBe("unknown");
  });

  it("lists what is done and what is left", () => {
    expect(states(site, false, keys("active"))).toEqual({ access: "done", key: "done", rules: "todo", branch: "todo" });
    expect(states(all["acme/demo-api"]!, false, keys("active"))).toEqual({
      access: "done",
      key: "done",
      rules: "done",
      branch: "done",
    });
  });

  it("has no step for what the project does not expect", () => {
    expect(states(all["acme/demo-lib"]!, false, [])).toEqual({ access: "done" });
  });

  it("takes rules that cannot be read for neither good nor to do", () => {
    expect(states(all["acme/demo-cli"]!, false, [])).toEqual({ access: "todo", rules: "unknown", branch: "done" });
    expect(states({ ...site, definition: "invalid", rules: [] }, false, [])["rules"]).toBe("unknown");
  });

  it("knows only that access is missing when GitHub hides the repository", () => {
    expect(states(site, true, keys("active"))).toEqual({ access: "todo", key: "done" });
    expect(stepsOf(null, false, keys("active"))).toEqual([]);
  });

  it("names the repositories on GitHub, once each", () => {
    const on = (remote: string) => ({ environment: {} as EnvironmentSnapshot, repository: { remote } });
    const project = { clones: ["github/a/b", "gitlab/a/b", "github/a/b"].map(on) } as unknown as Project;
    expect(repositoriesOf(project)).toEqual(["a/b"]);
  });
});
