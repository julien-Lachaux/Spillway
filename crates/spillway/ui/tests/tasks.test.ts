import { within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient } from "../src/data/client";
import type { TrackedTask } from "../src/data/types";
import { cardUrl } from "../src/model";
import { axeViolations } from "./axe";
import { choose, mount, unmountAll } from "./mount";

afterEach(unmountAll);

/** The fake tasks, one of them changed. */
async function changed(id: string, change: Partial<TrackedTask["task"]>) {
  const { items } = await fakeClient().tasks();
  return items.map((t) => (t.task.id === id ? { ...t, task: { ...t.task, ...change } } : t));
}

const workspace = { environment: "dev-server-1", workspace: "demo-site-feat-export" };

describe("the list of tasks", () => {
  it("shows where a task runs, its workspace and its card", async () => {
    const tasks = await changed("t-5", { ...workspace });
    const screen = mount(fakeClient({ tasks }), "#/tasks");
    const row = (await screen.findByRole("link", { name: tasks[4]!.task.title })).closest("tr")!;
    const link = (name: string) => within(row).getByRole("link", { name }).getAttribute("href");
    expect(link("dev-server-1")).toBe("#/environments/dev-server-1");
    expect(link("demo-site-feat-export")).toBe("#/workspaces/dev-server-1%2Fdemo-site-feat-export");
    expect(link("Carte Trello")).toBe("https://trello.com/c/c1");
  });

  it("announces a branch to create only for a task still waiting", async () => {
    const tasks = await changed("t-2", { branch: null });
    const screen = mount(fakeClient({ tasks }), "#/tasks");
    const { title, level } = tasks[1]!.task;
    const row = (await screen.findByRole("link", { name: title })).closest("tr")!;
    expect(within(row).getByText(`niveau ${level}`)).toBeTruthy();
    expect(within(row).queryByText(/branche à créer/)).toBeNull();
  });

  it("clears filters that match nothing, and keeps the focus", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/tasks");
    const state = await screen.findByRole("combobox", { name: "État" });
    await choose(user, state, "Terminée");
    await choose(user, screen.getByRole("combobox", { name: "Projet" }), "demo-api");
    await user.click(screen.getByRole("button", { name: "Effacer les filtres" }));
    expect(screen.getByText("6 tâches")).toBeTruthy();
    expect(document.activeElement).toBe(state);
  });
});

describe("one task", () => {
  it("shows the lines of a review as one text, without the runs of empty lines", async () => {
    const review = { reviewer: "a@1", state: "changes", workspace: null };
    const remarks = ["", "First.", "", "  ", "", "  Indented.", "", "Last.", ""];
    const tasks = await changed("t-2", { review: { ...review, remarks } });
    const screen = mount(fakeClient({ tasks }), "#/tasks/local%2Ft-2");
    const block = await screen.findByRole("group", { name: "Remarques" });
    expect(block.textContent).toBe("First.\n\n  Indented.\n\nLast.");
    expect(block.getAttribute("tabindex")).toBe("0");
    expect(await axeViolations()).toEqual([]);
  });

  it("says the steps and the tests of the orchestrator in French", async () => {
    const progress = { percent: 60, done: ["prepare", "work", "tests"], current: "review" };
    const tasks = await changed("t-2", { progress, result: { files: [], tests: "green" } });
    const screen = mount(fakeClient({ tasks }), "#/tasks/local%2Ft-2");
    const card = (await screen.findByRole("heading", { name: "Avancement" })).closest("section")!;
    const steps = within(card).getAllByRole("listitem").map((item) => item.textContent);
    ["Préparation", "Travail de l'agent", "Tests", "Revue"].forEach((name, i) => expect(steps[i]).toContain(name));
    expect(screen.getByText("Réussis")).toBeTruthy();
  });

  it("does not retry while its workspace is down, and says why", async () => {
    const tasks = await changed("t-2", { ...workspace });
    const screen = mount(fakeClient({ tasks }), "#/tasks/local%2Ft-2");
    const button = await screen.findByRole("button", { name: "Relancer la tâche" });
    expect(button.getAttribute("aria-disabled")).toBe("true");
    expect(screen.getByText(/relancez d'abord l'atelier/)).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
  });

  it("leads to the workspace where the work can be tried", async () => {
    const tasks = await changed("t-3", { environment: "local", workspace: "demo-site-fix-login" });
    const screen = mount(fakeClient({ tasks }), "#/tasks/local%2Ft-3");
    const url = "https://demo-site-fix-login.dev.example.com";
    expect((await screen.findByRole("link", { name: `${url} (s'ouvre dans le navigateur)` })).getAttribute("href")).toBe(url);
    expect(screen.getByText("Réussis")).toBeTruthy();
    expect(screen.getByText("En attente", { selector: "dd .badge" })).toBeTruthy();
  });

  it("makes a card address only of an id that is nothing else", async () => {
    expect(cardUrl("Ab12")).toBe("https://trello.com/c/Ab12");
    for (const id of ["", "../x", "a?b", "a b", "a#"]) expect(cardUrl(id)).toBeNull();
  });
});

describe("the orchestrator", () => {
  it("has its tasks, projects and processes in tabs", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/orchestrator");
    expect((await screen.findByRole("tab", { name: "Tâches (6)" })).getAttribute("aria-selected")).toBe("true");
    await user.click(screen.getByRole("tab", { name: "Projets (3)" }));
    expect(screen.getByRole("link", { name: "demo-site" })).toBeTruthy();
    await user.click(screen.getByRole("tab", { name: "Processus (3)" }));
    expect(screen.getByRole("columnheader", { name: "Emplacement" })).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
  });

  it("shows the tab of the address, from a link or the menu", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/orchestrator/processes");
    const selected = (name: RegExp) => screen.getByRole("tab", { name }).getAttribute("aria-selected");
    await screen.findByRole("tab", { name: /^Processus/ });
    expect(selected(/^Processus/)).toBe("true");

    location.hash = "#/orchestrator/projects";
    await expect.poll(() => selected(/^Projets/)).toBe("true");
    await user.click(screen.getByRole("link", { name: "Orchestrateur" }));
    await expect.poll(() => selected(/^Tâches/)).toBe("true");
    expect(document.activeElement).toBe(screen.getByRole("heading", { level: 1 }));

    // Chosen by hand, then the menu again.
    await user.click(screen.getByRole("tab", { name: /^Projets/ }));
    expect(location.hash).toBe("#/orchestrator/projects");
    await user.click(screen.getByRole("link", { name: "Orchestrateur" }));
    await expect.poll(() => selected(/^Tâches/)).toBe("true");
  });

  it("keeps the focus on the tabs while the arrows move between them", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/orchestrator");
    (await screen.findByRole("tab", { name: /^Tâches/ })).focus();
    await user.keyboard("{ArrowRight}");
    await expect.poll(() => location.hash).toBe("#/orchestrator/projects");
    await user.keyboard("{ArrowRight}");
    await expect.poll(() => location.hash).toBe("#/orchestrator/processes");
    expect(document.activeElement).toBe(screen.getByRole("tab", { name: /^Processus/ }));
  });
});

describe("a new task", () => {
  it("is linked to the Trello card whose address is given", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const create = vi.spyOn(client, "createTask");
    const screen = mount(client, "#/tasks/new");
    const body = within(document.body);
    await user.type(await body.findByLabelText("Titre"), "Add a footer");
    await user.type(body.getByLabelText("Consignes"), "Made-up.");
    const card = body.getByLabelText(/^Carte Trello/);
    await user.type(card, "https://example.com/c/x");
    await user.type(body.getByLabelText("Liste de la carte"), "To do");
    await user.click(body.getByRole("button", { name: "Créer la tâche" }));
    expect((await body.findByRole("alert")).textContent).toContain("Adresse de carte Trello attendue");
    expect(create).not.toHaveBeenCalled();
    await user.clear(card);
    await user.type(card, "https://trello.com/c/Ab12/a-card");
    await user.clear(body.getByLabelText("Liste de la carte"));
    await user.type(body.getByLabelText("Liste de la carte"), "To do");
    await user.click(body.getByRole("button", { name: "Créer la tâche" }));
    await screen.findByRole("heading", { level: 1, name: "Add a footer" });
    expect(create.mock.calls[0]![0].card).toEqual({ id: "Ab12", title: "Add a footer", list: "To do" });
  });
});
