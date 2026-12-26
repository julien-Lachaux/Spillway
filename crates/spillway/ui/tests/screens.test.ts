import userEvent from "@testing-library/user-event";
import { within } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";

import { fakeClient } from "../src/data/client";
import { axeViolations } from "./axe";
import { choose, mount, unmountAll } from "./mount";

afterEach(unmountAll);

const title = (screen: ReturnType<typeof mount>, name: string) =>
  screen.findByRole("heading", { level: 1, name });

describe("the orchestrator, tasks, activity and journal screens", () => {
  it("does not say that a silent orchestrator is stopped", async () => {
    const screen = mount(fakeClient(), "#/orchestrator/processes");
    const row = (await screen.findByRole("link", { name: "Service sur dev-server-2" })).closest("tr")!;
    expect(row.textContent).toContain("État inconnu");
  });

  it("filters tasks, and opens one as text only", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/tasks");
    await screen.findByText("5 tâches");
    expect(screen.getByText(/rien n'est affiché pour : dev-server-2/)).toBeTruthy();
    await choose(user, screen.getByRole("combobox", { name: "État" }), "En échec");
    expect(screen.getByText("1 tâche")).toBeTruthy();
    await user.click(screen.getByRole("link", { name: "Export the list" }));
    await title(screen, "Export the list");
    expect(screen.getByText("Tests still fail after two attempts.")).toBeTruthy();
  });

  it("shows instructions that look like markup as text", async () => {
    const client = fakeClient();
    const { items } = await client.tasks();
    const hostile = "<img src=x onerror=alert(1)>";
    const tasks = [{ ...items[0]!, task: { ...items[0]!.task, instructions: hostile } }];
    const screen = mount(fakeClient({ tasks }), "#/tasks/local%2Ft-1");
    expect(await screen.findByText(hostile)).toBeTruthy();
    expect(document.querySelector("main img")).toBeNull();
  });

  it("raises the tasks that wait for the operator", async () => {
    const screen = mount(fakeClient(), "#/overview");
    const section = await screen.findByRole("region", { name: /^À traiter/ });
    const link = within(section).getByRole("link", { name: "Voir la tâche : Validation attendue : Rewrite the billing rules" });
    expect(link.getAttribute("href")).toBe("#/tasks/local%2Ft-4");
  });

  it("lists the activity, newest first, with a way to the task", async () => {
    const screen = mount(fakeClient(), "#/activity");
    const link = await screen.findByRole("link", { name: "Ouvrir : Revue en attente, t-3" });
    expect(link.getAttribute("href")).toBe("#/tasks/local%2Ft-3");
  });

  it("lists the journal and filters it by environment", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/journal");
    const feed = await screen.findByRole("list", { name: "Journal" });
    expect(within(feed).getAllByRole("listitem")).toHaveLength(9);
    await choose(user, screen.getByRole("combobox", { name: "Environnement" }), "dev-server-1");
    const rows = within(screen.getByRole("list", { name: "Journal" })).getAllByRole("listitem");
    expect(rows).toHaveLength(3);
    expect(rows[2]!.textContent).toContain("Niveau 5 de « billing-rules » validé par operator");
    expect(rows[2]!.textContent).toContain("Validation · dev-server-1");
  });

  it("offers the events of workspaces, environments, rules and projects in the journal", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/journal");
    const feed = await screen.findByRole("list", { name: "Journal" });
    for (const [type, line] of [
      ["Atelier", "Atelier feat/export créé"],
      ["Environnement", "Connexion perdue avec dev-server-2"],
      ["Règle", "Règle « Analyse de sécurité à chaque push » : succès (1 min 08 s)"],
      ["Projet", "Orchestrateur démarré sur local"],
    ] as const) {
      await choose(user, screen.getByRole("combobox", { name: "Type d'événement" }), type);
      expect(feed.textContent).toContain(line);
    }
  });

  it.each(["#/orchestrator", "#/tasks", "#/tasks/local%2Ft-3", "#/activity", "#/journal", "#/configuration"])(
    "has no violation that axe can see without a browser on %s",
    async (hash) => {
      const screen = mount(fakeClient(), hash);
      await screen.findByRole("heading", { level: 1 });
      await expect.poll(() => document.querySelector("main table, main dl, main ul a, main ol a")).toBeTruthy();
      expect(await axeViolations()).toEqual([]);
    },
  );
});

describe("the shortcuts", () => {
  it("go to a section with g then a letter", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/overview");
    await screen.findByRole("list", { name: "Indicateurs" });
    await user.keyboard("gj");
    await title(screen, "Journal");
    await user.keyboard("jge");
    await title(screen, "Environnements");
  });

  it("are ignored in a field", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/tasks");
    (await screen.findByRole("combobox", { name: "État" })).focus();
    await user.keyboard("gj");
    expect(location.hash).toBe("#/tasks");
  });

  it("can be turned off in the configuration, then on again", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/configuration/shortcuts");
    const box = await screen.findByRole("checkbox", { name: /raccourcis/ });
    await user.click(box);
    await expect.poll(() => (box as HTMLInputElement).checked).toBe(false);
    box.blur();
    await user.keyboard("gj");
    expect(location.hash).toBe("#/configuration/shortcuts");
    await user.click(box);
    box.blur();
    await user.keyboard("gj");
    await title(screen, "Journal");
  });
});
