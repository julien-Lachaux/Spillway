import { screen as page, waitFor, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { fakeClient } from "../src/data/client";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

describe("the configuration rubrics", () => {
  it("shows one at a time, and says which", async () => {
    const screen = mount(fakeClient(), "#/configuration");
    const nav = await screen.findByRole("navigation", { name: "Rubriques de configuration" });
    expect(nav.querySelector("[aria-current=page]")!.textContent).toBe("GitHub");
    expect(screen.queryByRole("heading", { name: "Seuils d'alerte" })).toBeNull();
    location.hash = "#/configuration/versions";
    expect(await screen.findByText("spillway (ce poste)", { exact: false })).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
  });
});

describe("the limits", () => {
  it("saves the workstation's at once, and asks a remote one for its own", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const screen = mount(client, "#/configuration/limits");
    const limit = async (name: string) => (await client.listEnvironments()).find((e) => e.name === name)!.info!.limits.max_workspaces;
    const local = await screen.findByRole("spinbutton", { name: "Limite de local" });
    await user.clear(local);
    await user.type(local, "6");
    await user.click(screen.getByRole("button", { name: "Enregistrer la limite de local" }));
    expect(await screen.findByText("Limite enregistrée.")).toBeTruthy();
    await waitFor(async () => expect(await limit("local")).toBe(6));
    await user.click(await screen.findByRole("button", { name: "Demander la limite de dev-server-1" }));
    expect(await screen.findByText("Demande envoyée : le service de dev-server-1 l'applique.")).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
  });
});

describe("an environment's own thresholds", () => {
  it("replaces the global one for it, until the field is emptied", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const screen = mount(client, "#/configuration/alerts");
    const own = await screen.findByRole("spinbutton", { name: "Seuil Mémoire de local (%)" });
    const save = screen.getByRole("button", { name: "Enregistrer les seuils de local" });
    await user.type(own, "1");
    await user.click(save);
    await waitFor(async () =>
      expect((await client.configuration()).environment_thresholds).toEqual({ local: { memory: 1 } }),
    );
    await user.clear(own);
    await user.click(save);
    await waitFor(async () => expect((await client.configuration()).environment_thresholds).toEqual({}));
    expect(await axeViolations()).toEqual([]);
  });
});

describe("the versions", () => {
  it("says a newer one is published and asks for it, after a question", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const screen = mount(client, "#/configuration/versions");
    expect(await screen.findByText("La version 0.2.0 est disponible")).toBeTruthy();
    expect(screen.getByText("Ce poste se met à jour à la demande", { exact: false })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Tout mettre à jour vers 0.2.0" }));
    await user.click(within(await page.findByRole("alertdialog")).getByRole("button", { name: "Mettre à jour" }));
    await waitFor(async () =>
      expect((await client.listEnvironments()).find((e) => e.name === "local")!.version).toBe("0.2.0"),
    );
    expect(await axeViolations()).toEqual([]);
  });

  it("does not call anything up to date when the releases cannot be read", async () => {
    const client = fakeClient();
    client.latestRelease = () => Promise.reject(new Error("unreachable"));
    const screen = mount(client, "#/configuration/versions");
    expect(await screen.findByText("Impossible de savoir", { exact: false })).toBeTruthy();
    expect(screen.queryByText("Tout est à jour")).toBeNull();
    expect(screen.queryByRole("button", { name: /Tout mettre à jour/ })).toBeNull();
  });
});

describe("the orchestrator's defaults", () => {
  it("are saved, and the preferred environment is preselected for a task", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const screen = mount(client, "#/configuration/orchestrator");
    const execution = await screen.findByRole("combobox", { name: "Environnement d'exécution par défaut des tâches" });
    await user.click(execution);
    await user.click(await screen.findByRole("option", { name: "dev-server-1" }));
    expect(await screen.findByText("Valeur par défaut enregistrée.")).toBeTruthy();
    expect((await client.configuration()).defaults).toEqual({ orchestrator: "", execution: "dev-server-1" });
    expect(await axeViolations()).toEqual([]);
  });
});

describe("the model providers", () => {
  it("show access, quota and note, test one, and list the matrix", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const screen = mount(client, "#/configuration/providers");
    expect(await screen.findByText("≈ 40 requêtes par minute")).toBeTruthy();
    expect(screen.getByText("Passe en premier à niveau égal.")).toBeTruthy();
    expect(await screen.findByRole("rowheader", { name: /example-provider\/small@1/ })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Tester example-provider sur local" }));
    expect(await screen.findByText("example-provider testé sur local : connecté.")).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
  });
});

/** One provider on two environments, as a test of it answers for both. */
async function twoPlaces(answering: string[], unanswered: string[] = []) {
  const client = fakeClient();
  const base = await client.configuration();
  const row = (environment: string, responds: boolean | null) => ({ provider: "example", environment, configured: true, responds });
  client.configuration = async () => ({ ...base, providers: [row("local", null), row("dev-server-1", null)], unanswered: [] });
  client.testProviders = async () => ({ ...base, providers: answering.map((e) => row(e, true)), unanswered });
  return client;
}

describe("the test of one provider on one environment", () => {
  it("does not say tested when that environment did not answer", async () => {
    const user = userEvent.setup();
    const screen = mount(await twoPlaces(["local"], ["dev-server-1"]), "#/configuration/providers");
    await user.click(await screen.findByRole("button", { name: "Tester example sur dev-server-1" }));
    expect(await screen.findByText("dev-server-1 n'a pas répondu", { exact: false })).toBeTruthy();
    expect(screen.queryByText("testé sur", { exact: false })).toBeNull();
    expect(screen.getAllByRole("rowheader", { name: "example" })).toHaveLength(2);
    expect(await axeViolations()).toEqual([]);
  });

  it("names the environment it was tested on", async () => {
    const user = userEvent.setup();
    const screen = mount(await twoPlaces(["local", "dev-server-1"]), "#/configuration/providers");
    await user.click(await screen.findByRole("button", { name: "Tester example sur dev-server-1" }));
    expect(await screen.findByText("example testé sur dev-server-1 : connecté.")).toBeTruthy();
  });
});

describe("an environment that gave no providers", () => {
  it("is listed by name with the possible cause, also when no provider is left", async () => {
    const client = fakeClient();
    const base = await client.configuration();
    client.configuration = async () => ({ ...base, providers: [], unanswered: ["local", "dev-server-2"] });
    const screen = mount(client, "#/configuration/providers");
    const list = await screen.findByRole("list", { name: "Environnements sans réponse sur leurs fournisseurs" });
    expect(list.textContent).toContain("local : n'a pas donné ses fournisseurs");
    expect(list.textContent).toContain("quota, note ou models");
    expect(list.textContent).toContain("dev-server-2 : injoignable");
    expect(screen.queryByText("Aucun fournisseur déclaré à Spillway")).toBeNull();
  });
});
