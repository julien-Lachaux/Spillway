import userEvent from "@testing-library/user-event";
import { screen as page, within } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";

import { fakeClient } from "../src/data/client";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

describe("the projects screen", () => {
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
    expect(screen.getByText("feat/tokens")).toBeTruthy();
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

describe("the project screen", () => {
  it("sums the project up: version, commands and orchestrator", async () => {
    const screen = mount(fakeClient(), "#/projects/demo-api");
    await screen.findByRole("heading", { level: 1, name: "demo-api" });
    const summary = document.querySelector(".summary")!.textContent;
    expect(summary).toContain("Satisfaite par le client 0.1.0");
    expect(summary).toContain("Poste de travail");
    expect(screen.getByRole("link", { name: "Gérer l'orchestrateur du projet" })).toBeTruthy();
    expect(screen.queryByText("Projet sans commande de démarrage")).toBeNull();
  });

  it("warns of a project without a start command", async () => {
    const screen = mount(fakeClient(), "#/projects/demo-lib");
    expect(await screen.findByText("Projet sans commande de démarrage")).toBeTruthy();
  });
});

it("opens a group on the projects it holds", async () => {
  const user = userEvent.setup();
  const screen = mount(fakeClient(), "#/groups");
  const link = await screen.findByRole("link", { name: "tools" });
  link.focus();
  await user.keyboard("{Enter}");
  await screen.findByRole("heading", { level: 1, name: "tools" });
  const table = screen.getByRole("region", { name: "Projets du groupe tools" });
  expect(within(table).getByRole("link", { name: "tools/demo-cli" })).toBeTruthy();
  expect(await axeViolations()).toEqual([]);
});

it("creates a project or links a repository from the list", async () => {
  const screen = mount(fakeClient({ github: "octo-example" }), "#/projects");
  const link = await screen.findByRole("link", { name: "Lier un dépôt existant" });
  expect(screen.getByRole("link", { name: "Créer un projet" }).getAttribute("href")).toBe("#/new-project");
  await userEvent.setup().click(link);
  const dialog = await page.findByRole("dialog", { name: "Lier un dépôt existant" });
  expect(await within(dialog).findByRole("radio", { name: "Choisir acme/demo-docs" })).toBeTruthy();
});
