import userEvent from "@testing-library/user-event";
import { within } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";

import { fakeClient } from "../src/data/client";
import fake from "../src/data/fake.json";
import type { EnvironmentSnapshot } from "../src/data/types";
import { projects } from "../src/model";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

const environments = fake.environments as unknown as EnvironmentSnapshot[];

describe("the projects screen", () => {
  it("gathers the clones and workspaces of every environment", () => {
    const all = projects(environments);
    expect(all.map((p) => p.id)).toEqual(["demo-api", "demo-lib", "demo-site"]);
    const api = all[0]!;
    expect(api.clones.map((c) => c.environment.name)).toEqual(["dev-server-1", "dev-server-2"]);
    expect(api.workspaces).toHaveLength(2);
  });

  it("reads the group from the project id", () => {
    const [local] = environments;
    const [repository] = local!.repositories!;
    const [grouped] = projects([
      { ...local!, workspaces: [], repositories: [{ ...repository!, project: "shop/front" }] },
    ]);
    expect(grouped?.group).toBe("shop");
  });

  it("lists the projects, what they lack and what is unknown", async () => {
    const screen = mount(fakeClient(), "#/projects");
    const lib = (await screen.findByRole("rowheader", { name: /^demo-lib/ })).closest("tr")!;
    expect(lib.textContent).toContain("Sans commande de démarrage");
    expect(lib.textContent).toContain("Non définie");
    expect(screen.getByText(/aucune donnée reçue : dev-server-3, dev-server-4/)).toBeTruthy();
  });

  it("opens a project with the keyboard: its clones and workspaces", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/projects");
    (await screen.findByRole("link", { name: "demo-api" })).focus();
    await user.keyboard("{Enter}");
    const title = await screen.findByRole("heading", { level: 1, name: "demo-api" });
    await expect.poll(() => document.activeElement).toBe(title);
    const clones = screen.getByRole("region", { name: "Clones du projet" });
    expect(within(clones).getAllByRole("rowheader")).toHaveLength(2);
    expect(clones.textContent).toContain("Périmé");
    expect(screen.getByText("demo-api-feat-tokens")).toBeTruthy();
  });

  it("says when the project is not known", async () => {
    const screen = mount(fakeClient(), "#/projects/nowhere");
    expect(await screen.findByText("Ce projet n'est pas connu.")).toBeTruthy();
  });

  it.each(["#/projects", "#/projects/demo-api"])(
    "has no violation that axe can see without a browser on %s",
    async (hash) => {
      const screen = mount(fakeClient(), hash);
      await screen.findAllByRole("table");
      expect(await axeViolations()).toEqual([]);
    },
  );
});
