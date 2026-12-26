import { afterEach, describe, expect, it } from "vitest";

import { fakeClient } from "../src/data/client";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

const row = async (screen: ReturnType<typeof mount>) =>
  (await screen.findByRole("rowheader", { name: "dev-server-1" })).closest("tr")!;

describe("the runners screen", () => {
  it("sums up the queue of each runner", async () => {
    const screen = mount(fakeClient(), "#/runners");
    const cells = [...(await row(screen)).querySelectorAll("td")].map((c) => c.textContent?.trim());
    expect(cells.slice(1, 3)).toEqual(["1 / 1 test · demo-api", "1"]);
    expect(cells[4]).toContain("Échec");
    expect(cells[4]).toContain("e2e");
  });

  it("names what runs and leads to the queue", async () => {
    const screen = mount(fakeClient(), "#/runners");
    expect((await row(screen)).textContent).toContain("test · demo-api");
    screen.getByRole("link", { name: "Voir la file de dev-server-1" }).click();
    await screen.findByRole("heading", { level: 1, name: "dev-server-1" });
    await expect.poll(() => screen.queryByRole("tab", { name: "File", selected: true })).toBeTruthy();
  });

  it("does not take a silent runner for an idle one", async () => {
    const client = fakeClient();
    const screen = mount({ ...client, listRuns: () => Promise.reject(new Error("no")) }, "#/runners");
    expect((await row(screen)).textContent).toContain("Inconnu");
  });

  it("has no violation that axe can see without a browser", async () => {
    const screen = mount(fakeClient(), "#/runners");
    await row(screen);
    expect(await axeViolations()).toEqual([]);
  });
});
