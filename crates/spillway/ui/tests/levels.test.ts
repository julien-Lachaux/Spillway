import { within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { fakeClient } from "../src/data/client";
import type { Matrix, TrackedTask } from "../src/data/types";
import { modelsOf, topByDefault } from "../src/matrix";
import { axeViolations } from "./axe";
import { choose, mount, unmountAll } from "./mount";

afterEach(unmountAll);

const matrix: Matrix = await fakeClient().matrix();

/** The task that waits for the top level, changed. */
async function approval(change: Partial<TrackedTask["task"]>) {
  const { items } = await fakeClient().tasks();
  return items.map((t) => (t.task.id === "t-4" ? { ...t, task: { ...t.task, ...change } } : t));
}

describe("the matrix", () => {
  it("keeps the order of the pick and leaves a private project the models it may have", () => {
    const open = modelsOf(matrix, 1, "demo-site");
    expect(open.map((m) => [m.access, m.excluded])).toEqual([
      ["free", false],
      ["subscription", false],
    ]);
    expect(modelsOf(matrix, 1, "demo-api").map((m) => m.excluded)).toEqual([true, false]);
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
      expect.stringContaining("provider-a/example-medium-free@1"),
      expect.stringContaining("provider-b/example-medium@1"),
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

  it("says when there is no matrix, and can still be created", async () => {
    const client = { ...fakeClient(), matrix: () => Promise.reject(new Error("matrix_unavailable")) };
    mount(client, "#/tasks/new");
    expect(await screen.findByText(/Matrice illisible/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Créer la tâche" })).toBeTruthy();
  });
});

describe("a task that waits for the highest level", () => {
  it("says what approving allows, and can be lowered once confirmed", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/tasks/local%2Ft-4");
    expect(await screen.findByText(/Valider autorise les modèles Anthropic du niveau 5/)).toBeTruthy();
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
