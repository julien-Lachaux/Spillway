import { waitFor } from "@testing-library/dom";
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
