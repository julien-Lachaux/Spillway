import { afterEach, describe, expect, it } from "vitest";

import { fakeClient } from "../src/data/client";
import fake from "../src/data/fake.json";
import type { EnvironmentSnapshot } from "../src/data/types";
import { webLink } from "../src/url";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

async function section(name: string) {
  const screen = mount(fakeClient());
  return (await screen.findByRole("region", { name })) as HTMLElement;
}

describe("the environments screen", () => {
  it("lists every environment of the data", async () => {
    const screen = mount(fakeClient());
    const titles = await screen.findAllByRole("heading", { level: 2 });
    expect(titles.map((title) => title.textContent?.replace("▸", "").trim())).toEqual(
      fake.environments.map((e) => e.name ?? e.address),
    );
  });

  it("shows the workspaces of a reachable environment", async () => {
    const local = await section("local");
    expect(local.textContent).toContain("Joignable");
    expect(local.querySelectorAll("tbody tr")).toHaveLength(2);
    expect(local.textContent).toContain("Pas d'URL");
    expect(local.querySelector("a")?.getAttribute("href")).toBe(
      "https://demo-site-fix-login.dev.example.com",
    );
    expect(local.textContent).not.toContain("Dernières données connues");
  });

  it("says why a workspace failed", async () => {
    const one = await section("dev-server-1");
    expect(one.textContent).toContain("En échec");
    expect(one.textContent).toContain("workspace.up ended with status 1");
    expect(one.textContent).toContain("Suppression");
  });

  it("marks the data of an unreachable environment as old", async () => {
    const stale = await section("dev-server-2");
    expect(stale.textContent).toContain("Injoignable");
    expect(stale.textContent).toContain("connection timed out");
    expect(stale.textContent).toContain("Dernières données connues");
    expect(stale.querySelector("time")?.getAttribute("datetime")).toBe("2026-12-22T17:30:00Z");
  });

  it("does not take never read for empty", async () => {
    const never = await section("dev-server-4");
    expect(never.textContent).toContain("Ateliers inconnus");
    expect(never.textContent).not.toContain("Aucun atelier");
  });

  it("says which side to update when incompatible", async () => {
    const other = await section("dev-server-3");
    expect(other.textContent).toContain("Incompatible");
    expect(other.textContent).toContain("update the spillway client");
  });

  it("shows how to confirm an environment without a host key", async () => {
    const bare = await section("agent@dev-server-5.example.com");
    expect(bare.textContent).toContain("Non confirmé");
    expect(bare.textContent).toContain("spillway env add");
    expect(bare.textContent).not.toContain("Ateliers inconnus");
  });

  it("shows an empty environment and an empty list", async () => {
    const [local] = fake.environments as EnvironmentSnapshot[];
    const empty = mount(fakeClient({ environments: [{ ...local!, workspaces: [] }] }));
    expect(await empty.findByText("Aucun atelier.")).toBeTruthy();
    const none = mount(fakeClient({ environments: [] }));
    expect(await none.findByText("Aucun environnement.")).toBeTruthy();
  });

  it("offers to retry when the data cannot be read", async () => {
    let calls = 0;
    const screen = mount({
      ...fakeClient(),
      listEnvironments: () => (calls++ ? Promise.resolve([]) : Promise.reject(new Error("no"))),
    });
    (await screen.findByRole("button", { name: "Réessayer" })).click();
    expect(await screen.findByText("Aucun environnement.")).toBeTruthy();
  });

  it("does not link what is not a web address", () => {
    expect(webLink("https://a.example.com")).toBe("https://a.example.com");
    for (const bad of ["javascript:alert(1)", "data:text/html,x", "file:///etc/passwd", " x"]) {
      expect(webLink(bad)).toBeNull();
    }
  });
});
