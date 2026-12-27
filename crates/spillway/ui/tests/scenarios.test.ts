import { describe, expect, it } from "vitest";

import { fakeClient } from "../src/data/client";
import { only, scenario } from "../stories/screens/scenarios";

const names = async (data: ReturnType<typeof scenario>) =>
  (await fakeClient(data).listEnvironments()).map(({ name, status }) => `${name} ${status}`);

describe("the scenarios of the screens", () => {
  it.each([
    ["normal", ["local ok", "dev-server-1 ok"]],
    ["unreachable", ["local ok", "dev-server-1 ok", "dev-server-2 stale"]],
    ["incompatible", ["local ok", "dev-server-1 ok", "dev-server-3 incompatible"]],
    ["empty", ["local ok"]],
    ["first", ["local ok"]],
  ] as const)("%s shows its environments", async (name, environments) => {
    expect(await names(scenario(name))).toEqual(environments);
  });

  it("say nothing of an environment that is not shown", () => {
    const { environments, ...rest } = only(["local"]);
    expect(environments).toHaveLength(1);
    for (const key of ["attention", "notices", "journal", "approvals", "orchestrators"] as const) {
      expect(rest[key]!.map((one) => one.environment).filter((name) => name !== "local")).toEqual([]);
    }
    expect(rest.projects!.flatMap((p) => p.clones).every((c) => c.environment === "local")).toBe(true);
  });

  it("hold nothing without data, and open the first launch only the first time", async () => {
    for (const name of ["empty", "first"] as const) {
      const client = fakeClient(scenario(name));
      expect(await client.projects()).toEqual([]);
      expect((await client.tasks()).items).toEqual([]);
      expect(await client.attention()).toEqual([]);
      expect((await client.configuration()).welcome.closed).toBe(name === "empty");
    }
  });
});
