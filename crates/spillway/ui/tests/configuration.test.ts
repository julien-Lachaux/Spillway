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
    expect(await screen.findByText("Fournisseurs testés.")).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
  });
});

describe("a provider that cannot be tested alone", () => {
  it("keeps every row and says so", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    client.testProviders = async () => ({ ...(await client.configuration()), providers: [] });
    const screen = mount(client, "#/configuration/providers");
    await user.click(await screen.findByRole("button", { name: "Tester example-provider sur local" }));
    expect(await screen.findByText("n'a pas pu être testé seul", { exact: false })).toBeTruthy();
    expect(screen.getByRole("rowheader", { name: "other-provider" })).toBeTruthy();
  });
});
