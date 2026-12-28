import { within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient, type FakeData } from "../src/data/client";
import { CommandFailure } from "../src/failure";
import { axeViolations } from "./axe";
import { choose, mount, unmountAll } from "./mount";

afterEach(unmountAll);

const page = within(document.body);
const read = fakeClient();
const [environments, orchestrators, configuration] = await Promise.all([
  read.listEnvironments(),
  read.orchestrators(),
  read.configuration(),
]);
const local = orchestrators.find((o) => o.environment === "local")!;
const start = { name: "Démarrer l'orchestrateur de ce poste" };
const stop = { name: "Arrêter l'orchestrateur de ce poste" };
const steps = { name: "Avant de lancer une tâche" };
const card = () => page.findByRole("region", { name: "Orchestrateur de ce poste" });
const given = (data: Partial<FakeData>) => fakeClient({ environments, ...data });

describe("the orchestrator of this workstation", () => {
  it("is started, says how long it runs, and is stopped after a question that names the tasks", async () => {
    const user = userEvent.setup();
    mount(given({ orchestrators: [{ ...local, state: "stopped", since: null, own: false }] }), "#/orchestrator");
    const shown = within(await card());
    expect(shown.getByText("Arrêté")).toBeTruthy();
    expect(shown.getByText(/s'arrête quand vous quittez Spillway/)).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
    await user.click(shown.getByRole("button", start));
    expect(await shown.findByText("En marche")).toBeTruthy();
    await user.click(await shown.findByRole("button", stop));
    const question = within(await page.findByRole("alertdialog", { name: "Arrêter l'orchestrateur de ce poste ?" }));
    expect(question.getByText("Tâches en cours")).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
    await user.click(question.getByRole("button", { name: "Arrêter" }));
    expect(await shown.findByText("Arrêté")).toBeTruthy();
  });

  it("is not stopped here when it was started elsewhere", async () => {
    mount(given({ orchestrators: [{ ...local, own: false }] }), "#/orchestrator");
    const shown = within(await card());
    expect(shown.getByText(/démarré hors de Spillway/)).toBeTruthy();
    expect(shown.queryByRole("button")).toBeNull();
  });

  it("says why it did not start", async () => {
    const client = given({ orchestrators: [] });
    vi.spyOn(client, "startOrchestrator").mockRejectedValueOnce(new CommandFailure("orchestrator_failed", "no matrix"));
    mount(client, "#/orchestrator");
    const shown = within(await card());
    await userEvent.setup().click(shown.getByRole("button", start));
    expect(await shown.findByText("L'orchestrateur n'a pas démarré.")).toBeTruthy();
    expect(shown.getByText(/no matrix/)).toBeTruthy();
  });

  it("cannot be started where Spillway is not installed", async () => {
    const without = environments.map((e) => (e.name === "local" ? { ...e, status: "absent" as const, info: null } : e));
    mount(given({ environments: without, orchestrators: [] }), "#/orchestrator");
    const shown = within(await card());
    expect(shown.getByRole("button", start).getAttribute("aria-disabled")).toBe("true");
    expect(shown.getByText(/n'est pas installé sur ce poste/)).toBeTruthy();
  });
});

describe("the steps before a task", () => {
  it("lead from « Nouvelle tâche » without anything ready to the form", async () => {
    const user = userEvent.setup();
    const client = given({ orchestrators: [] });
    const assign = vi.spyOn(client, "assignProject");
    mount(client, "#/tasks/new");
    await choose(user, await page.findByRole("combobox", { name: "Projet" }), "demo-site");
    const shown = within(await page.findByRole("region", steps));
    const give = { name: "Confier demo-site à l'orchestrateur" };
    expect(shown.getByRole("button", give).getAttribute("aria-disabled")).toBe("true");
    expect(shown.getByText("Démarrez d'abord l'orchestrateur.")).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
    await user.click(shown.getByRole("button", start));
    await expect.poll(() => shown.getByRole("button", give).getAttribute("aria-disabled")).not.toBe("true");
    await user.click(shown.getByRole("button", give));
    expect(await page.findByRole("button", { name: "Créer la tâche" })).toBeTruthy();
    expect(assign).toHaveBeenCalledWith("local", "acme/demo-site");
    expect(page.queryByRole("region", steps)).toBeNull();
  });

  it("are on the page of the project until they are done", async () => {
    mount(given({ orchestrators: [{ ...local, projects: [] }] }), "#/projects/demo-site");
    const shown = within(await page.findByRole("region", steps));
    expect(shown.queryByRole("button", start)).toBeNull();
    await userEvent.setup().click(shown.getByRole("button", { name: "Confier demo-site à l'orchestrateur" }));
    await expect.poll(() => page.queryByRole("region", steps)).toBeNull();
  });

  it("lead to the provider and to the matrix", async () => {
    const providers = configuration.providers.map((p) => ({ ...p, configured: false }));
    const client = given({ configuration: { ...configuration, providers } });
    vi.spyOn(client, "modelMatrix").mockRejectedValue(new CommandFailure("matrix_unavailable"));
    mount(client, "#/projects/demo-site");
    const shown = within(await page.findByRole("region", steps));
    expect(shown.getByRole("link", { name: "Voir les fournisseurs" }).getAttribute("href")).toBe("#/configuration/providers");
    expect((await shown.findByRole("link", { name: "Écrire la matrice" })).getAttribute("href")).toBe("#/docs/model-routing");
  });

  it("ask for a project first when there is none", async () => {
    mount(given({ projects: [], orchestrators: [] }), "#/tasks/new");
    expect((await page.findByRole("link", { name: "Créer un projet" })).getAttribute("href")).toBe("#/new-project");
  });

  it("say in the form that the highest level needs isolation, before the task is refused", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/tasks/new");
    const project = await page.findByRole("combobox", { name: "Projet" });
    await choose(user, project, /^demo-lib /);
    await choose(user, page.getByRole("combobox", { name: "Niveau" }), /^5/);
    expect(await page.findByText(/cette tâche sera refusée/)).toBeTruthy();
    expect(page.getByRole("link", { name: "Changer le mode des agents" }).getAttribute("href")).toBe("#/projects/demo-lib");
  });
});

describe("a deployment without an orchestrator", () => {
  it("offers to start it and gives it the project", async () => {
    const user = userEvent.setup();
    const client = given({ orchestrators: [], github: "octo-example" });
    vi.spyOn(client, "deployments").mockResolvedValue([
      { environment: "local", repository: "acme/demo-site", next: "workspace", reason: null, at: null } as never,
    ]);
    vi.spyOn(client, "stepDeployment").mockResolvedValue({ next: "done", key: null, notes: [], url: null, undecided: [] } as never);
    mount(client, "#/deployment/local%2Facme%2Fdemo-site");
    await user.click(await page.findByRole("button", { name: "Démarrer l'orchestrateur et lui confier le projet" }));
    expect(await page.findByText(/L'orchestrateur de ce poste gère ce projet/)).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
  });
});
