import { describe, expect, it } from "vitest";

import { fakeClient } from "../src/data/client";
import { updateTargets, versionRows } from "../src/versions";

const environments = () => fakeClient().listEnvironments();

describe("the versions next to the client and the newest release", () => {
  it("offers an environment behind the client its version, and no other", async () => {
    const all = await environments();
    const local = all.find((e) => e.name === "local")!;
    const state = (installed: string, latest: string | null) => {
      local.version = installed;
      return versionRows("0.2.0", latest, [local], [])[1]!;
    };
    expect(state("0.1.0", null)).toMatchObject({ state: "behindClient", updatable: true });
    expect(state("0.2.0", "0.3.0")).toMatchObject({ state: "behindLatest", updatable: false });
    expect(state("0.2.0", "0.2.0")).toMatchObject({ state: "current", updatable: false });
    // Newer than both: never offered an older one.
    expect(state("0.4.0", "0.3.0")).toMatchObject({ state: "different", updatable: false });
    // Not comparable: nothing is offered.
    expect(state("0.1.0-rc.1", "0.3.0").updatable).toBe(false);
  });

  it("updates everything that is behind, the workstation last", async () => {
    const all = await environments();
    const { targets, left } = updateTargets("999.0.0", all);
    expect(targets.at(-1)).toBe("local");
    expect(left.length).toBeGreaterThan(0);
    expect(targets.filter((t) => left.includes(t))).toEqual([]);
    expect(updateTargets("0.0.1", all).targets).toEqual([]);
    expect(updateTargets(null, all).targets).toEqual([]);
  });
});
