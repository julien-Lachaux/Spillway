import { within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient } from "../src/data/client";
import type { ModelMatrix, TrackedTask } from "../src/data/types";
import { modelsOf, topByDefault, topOf } from "../src/matrix";
import { axeViolations } from "./axe";
import { choose, mount, unmountAll } from "./mount";

afterEach(unmountAll);

const matrix: ModelMatrix = await fakeClient().modelMatrix();

/** The task that waits for the top level, changed. */
async function approval(change: Partial<TrackedTask["task"]>) {
  const { items } = await fakeClient().tasks();
  return items.map((t) => (t.task.id === "t-4" ? { ...t, task: { ...t.task, ...change } } : t));
}

describe("the matrix", () => {
  it("keeps the order of the pick and leaves a private project the models it may have", () => {
    const open = modelsOf(matrix, 1, "demo-site");
    // The single-request lane is not one an agent takes.
    expect(open.map((m) => m.id)).toEqual(["example-provider/small@1"]);
    expect(modelsOf(matrix, 2, "demo-site").map((m) => [m.access, m.excluded])).toEqual([
      ["free", false],
      ["subscription", false],
    ]);
    expect(modelsOf(matrix, 2, "demo-api").map((m) => m.excluded)).toEqual([true, false]);
    expect(topOf(matrix)).toBe(5);
    expect(modelsOf(matrix, 9, "demo-api")).toEqual([]);
  });

  it("knows what uses the highest level by default", () => {
    expect(topByDefault(matrix, "demo-lib", "dev-back")).toBe("project");
    expect(topByDefault(matrix, "demo-api", "project-lead")).toBe("role");
    expect(topByDefault(matrix, "demo-api", "dev-back")).toBeNull();
  });
});

describe("a new task", () => {
  const screen = within(document.body);
  const models = (level: number) =>
    screen.findByRole("list", { name: new RegExp(`^Modèles du niveau ${level}`) });

  it("recalls the models of its level, with no choice of one", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/tasks/new");
    const listed = await models(2);
    expect(within(listed).getAllByRole("listitem").map((i) => i.textContent)).toEqual([
      expect.stringContaining("example-provider/medium-free@1"),
      expect.stringContaining("other-provider/medium@1"),
    ]);
    expect(screen.queryByRole("combobox", { name: "Modèle" })).toBeNull();
    expect(screen.getByText(/jamais de descente/)).toBeTruthy();
    await choose(user, screen.getByRole("combobox", { name: "Niveau" }), "5 · critique");
    await models(5);
    expect(screen.getByText(/attend votre validation avant/)).toBeTruthy();
    expect(screen.queryByText(/jamais de descente/)).toBeNull();
  });

  it("says when the role takes the highest level whatever was chosen", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/tasks/new");
    await choose(user, await screen.findByRole("combobox", { name: "Agent" }), "project-lead");
    await models(5);
    expect(screen.getByText(/il remplace le niveau choisi/)).toBeTruthy();
  });

  async function filled(client = fakeClient()) {
    const user = userEvent.setup();
    const create = vi.spyOn(client, "createTask");
    const approve = vi.spyOn(client, "approveTask");
    mount(client, "#/tasks/new");
    await user.type(await screen.findByRole("textbox", { name: "Titre" }), "A title");
    await user.type(screen.getByRole("textbox", { name: "Consignes" }), "Do it.");
    await choose(user, screen.getByRole("combobox", { name: "Niveau" }), "5 · critique");
    return { user, create, approve };
  }
  const box = () => screen.getByRole<HTMLInputElement>("checkbox", { name: /^Je valide maintenant/ });
  const submit = () => screen.getByRole("button", { name: "Créer la tâche" });

  it("validates a level 5 task only when ticked, unticked at first", async () => {
    const { user, create, approve } = await filled();
    expect(box().checked).toBe(false);
    await user.click(submit());
    await vi.waitFor(() => expect(location.hash).toMatch(/^#\/tasks\/local/));
    expect(create).toHaveBeenCalledOnce();
    expect(approve).not.toHaveBeenCalled();
  });

  it("creates, then validates, a ticked task", async () => {
    const { user, approve } = await filled();
    await user.click(box());
    expect(await axeViolations()).toEqual([]);
    await user.click(submit());
    await vi.waitFor(() => expect(approve).toHaveBeenCalledWith("local", "t-7"));
    await vi.waitFor(() => expect(location.hash).toBe("#/tasks/local%2Ft-7"));
  });

  it("forgets the tick when the level changes", async () => {
    const { user } = await filled();
    await user.click(box());
    await choose(user, screen.getByRole("combobox", { name: "Niveau" }), "2 · standard");
    expect(screen.queryByRole("checkbox", { name: /^Je valide/ })).toBeNull();
    await choose(user, screen.getByRole("combobox", { name: "Niveau" }), "5 · critique");
    expect(box().checked).toBe(false);
  });

  it("says that the validation was refused, and does not create the task twice", async () => {
    const client = { ...fakeClient(), approveTask: () => Promise.reject(new Error("journal_unavailable")) };
    const { user, create } = await filled(client);
    await user.click(box());
    await user.click(submit());
    expect(await screen.findByText(/créée, mais la validation a été refusée/)).toBeTruthy();
    expect(screen.getByText(/journal_unavailable/)).toBeTruthy();
    const link = screen.getByRole("link", { name: "Voir la tâche" });
    expect(link.getAttribute("href")).toBe("#/tasks/local%2Ft-7");
    expect(document.activeElement).toBe(link);
    expect(screen.queryByRole("button", { name: "Créer la tâche" })).toBeNull();
    await user.type(screen.getByRole("textbox", { name: "Titre" }), "{Enter}");
    expect(create).toHaveBeenCalledOnce();
  });

  it("says when there is no matrix, and can still be created", async () => {
    const client = { ...fakeClient(), modelMatrix: () => Promise.reject(new Error("unreadable")) };
    mount(client, "#/tasks/new");
    expect(await screen.findByText(/Matrice illisible/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Créer la tâche" })).toBeTruthy();
  });
});

describe("a task that waits for the highest level", () => {
  it("says what approving allows, and can be lowered once confirmed", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/tasks/local%2Ft-4");
    expect(await screen.findByText(/Valider autorise les modèles du niveau 5 ci-dessous/)).toBeTruthy();
    await screen.findByRole("list", { name: /^Modèles du niveau 5/ });
    expect(await axeViolations()).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Passer au niveau 4" }));
    const dialog = within(document.body).getByRole("alertdialog");
    await user.click(within(dialog).getByRole("button", { name: "Passer au niveau 4" }));
    expect(await within(document.body).findByText("Tâche passée au niveau 4.")).toBeTruthy();
    expect(screen.getByText("4 · difficile")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Valider le niveau 5" })).toBeNull();
  });

  it("is not lowered when its project takes the highest level by default", async () => {
    const screen = mount(fakeClient({ tasks: await approval({ project: "demo-lib" }) }), "#/tasks/local%2Ft-4");
    expect(await screen.findByText(/ne peut pas être baissé/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Passer au niveau 4" })).toBeNull();
    expect(screen.getByRole("button", { name: "Valider le niveau 5" })).toBeTruthy();
  });

  it("is approved for the highest level when failures moved a lower one up", async () => {
    const screen = mount(fakeClient({ tasks: await approval({ level: 4 }) }), "#/tasks/local%2Ft-4");
    expect(await screen.findByText(/de niveau 4 a maintenant besoin/)).toBeTruthy();
    await screen.findByRole("list", { name: /^Modèles du niveau 5/ });
    expect(screen.getByRole("button", { name: "Valider le niveau 5" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Passer au niveau/ })).toBeNull();
  });
});
