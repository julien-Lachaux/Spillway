import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient } from "../src/data/client";
import type { KnownGroup } from "../src/data/types";
import { CommandFailure } from "../src/failure";
import { agreed, isGroupName, isRepository, repositoryName } from "../src/model";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

const place = (screen: ReturnType<typeof mount>, environment: string) =>
  screen
    .getByRole("region", { name: /sur chaque environnement$/ })
    .querySelector(`a[href="#/environments/${environment}"]`)!
    .closest("tr")!;

describe("the values of a group", () => {
  it("knows a repository and a name before asking the environments", () => {
    for (const good of ["acme/context", "github/acme/context", "gitlab/acme/sub/context", "a.b/c_d"]) {
      expect(isRepository(good), good).toBe(true);
    }
    for (const bad of ["", "context", "a/b/c", "https://github.com/a/b", "a/..", "a/b c", "a/"]) {
      expect(isRepository(bad), bad).toBe(false);
    }
    expect(isGroupName("shop-2", false)).toBe(true);
    expect(isGroupName("Shop", false)).toBe(false);
    expect(isGroupName("Shop", true)).toBe(true);
    expect(isGroupName("a".repeat(101), false)).toBe(false);
    expect(repositoryName("github/acme/context")).toBe("acme/context");
    expect(repositoryName("gitlab/acme/context")).toBe("gitlab/acme/context");
  });

  it("takes no value as current when the environments differ", () => {
    const one = { description: "a", context: null, environments: ["local"] };
    const group = (values: KnownGroup["values"]): KnownGroup => ({ name: "g", values, places: [] });
    expect(agreed(group([]))).toBeNull();
    expect(agreed(group([one]))).toBe(one);
    expect(agreed(group([one, { ...one, description: "b" }]))).toBeNull();
  });
});

describe("the page of a group", () => {
  it("names the environments that are behind, and brings them up to date by saving again", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/groups/tools");
    await screen.findByRole("heading", { level: 1, name: "tools" });
    expect(place(screen, "local").textContent).toContain("À jour");
    expect(place(screen, "dev-server-2").textContent).toContain("Absent");
    expect(place(screen, "dev-server-4").textContent).toContain("Inconnu");
    await user.click(screen.getByRole("link", { name: "Modifier le groupe tools" }));
    const form = within(await page.findByRole("dialog"));
    expect(form.getByLabelText<HTMLInputElement>(/contexte partagé/).value).toBe("acme/tools-context");
    await user.click(form.getByRole("button", { name: "Enregistrer" }));
    await expect.poll(() => location.hash).toBe("#/groups/tools");
    await expect.poll(() => page.queryByRole("dialog")).toBeNull();
    await screen.findByRole("region", { name: /sur chaque environnement$/ });
    expect(place(screen, "dev-server-1").textContent).toContain("À jour");
  });

  it("says in French that the environments no longer agree", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    client.syncGroup = () => Promise.reject(new CommandFailure("values_differ"));
    const screen = mount(client, "#/groups/tools");
    await user.click(await screen.findByRole("button", { name: "Cloner le contexte sur dev-server-1" }));
    expect((await screen.findByRole("alert")).textContent).toContain("ne sont plus d'accord");
  });

  it("shows the key to add, then clones the context", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const sync = vi.spyOn(client, "syncGroup");
    const screen = mount(client, "#/groups/tools");
    await user.click(await screen.findByRole("button", { name: "Cloner le contexte sur dev-server-1" }));
    expect(await screen.findByText("https://github.com/acme/tools-context/settings/keys/new")).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Clé ajoutée, cloner" }));
    expect(await screen.findByText("Contexte à jour sur dev-server-1.")).toBeTruthy();
    expect(place(screen, "dev-server-1").textContent).toContain("Cloné, commit 0123456");
    expect(sync).toHaveBeenLastCalledWith("dev-server-1", "tools", "github/acme/tools-context");
  });

  it("offers no synchronisation while the environments differ", async () => {
    const screen = mount(fakeClient(), "#/groups/site");
    const banner = await screen.findByRole("region", { name: "Différent selon les environnements" });
    expect(banner.textContent).toMatch(/Sur local.*acme\/site-context/);
    expect(banner.textContent).toMatch(/Sur dev-server-1.*acme\/other-context/);
    expect(screen.queryByRole("button", { name: /contexte sur/ })).toBeNull();
    expect(await axeViolations()).toEqual([]);
  });
});

describe("the form of a group", () => {
  it("saves nothing until a version is chosen when the environments differ", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const save = vi.spyOn(client, "saveGroup");
    const screen = mount(client, "#/groups/site/edit");
    const form = within(await page.findByRole("dialog"));
    const context = form.getByLabelText<HTMLInputElement>(/contexte partagé/);
    expect(context.value).toBe("");
    const submit = form.getByRole("button", { name: "Enregistrer" });
    expect(submit.getAttribute("aria-disabled")).toBe("true");
    document.querySelector(".dialog form")!.dispatchEvent(new Event("submit", { cancelable: true }));
    expect(await form.findByText(/Choisissez d'abord une version/)).toBeTruthy();
    expect(save).not.toHaveBeenCalled();
    await user.click(form.getByRole("radio", { name: /site-context/ }));
    expect(context.value).toBe("acme/site-context");
    await user.click(submit);
    await expect.poll(() => location.hash).toBe("#/groups/site");
    expect(save.mock.lastCall![0]).toMatchObject({ name: "site", context: "acme/site-context", create: false });
    await expect.poll(() => screen.queryByText("Différent selon les environnements")).toBeNull();
  });

  it("creates a group without a context", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/groups");
    await user.click(await screen.findByRole("link", { name: "Nouveau groupe" }));
    const form = within(await page.findByRole("dialog"));
    const name = form.getByLabelText("Nom");
    await user.type(name, "tools");
    expect(form.getByText("Un groupe ou un projet porte déjà ce nom.")).toBeTruthy();
    expect(name.getAttribute("aria-invalid")).toBe("true");
    await user.clear(name);
    await user.type(name, "shop");
    const context = form.getByLabelText(/contexte partagé/);
    await user.type(context, "nope");
    expect(form.getByText("Format attendu : propriétaire/dépôt.")).toBeTruthy();
    await user.clear(context);
    await user.click(form.getByRole("button", { name: "Créer le groupe" }));
    await screen.findByRole("heading", { level: 1, name: "shop" });
    expect(screen.getByText(/Aucun dépôt de contexte partagé/)).toBeTruthy();
    expect(screen.getByText("Ce groupe ne contient encore aucun projet.")).toBeTruthy();
  });

  it("starts again when another group is edited", async () => {
    mount(fakeClient(), "#/new-group");
    expect(within(await page.findByRole("dialog")).getByLabelText("Nom")).toBeTruthy();
    location.hash = "#/groups/tools/edit";
    expect(await page.findByDisplayValue("acme/tools-context")).toBeTruthy();
    expect(page.queryByLabelText("Nom")).toBeNull();
    expect(document.title).toBe("Modifier le groupe tools · Spillway");
  });

  it("says in French why nothing was saved, with the words of the core apart", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    client.saveGroup = () => Promise.reject(new CommandFailure("no_environment", "no environment holds projects"));
    mount(client, "#/groups/tools/edit");
    const form = within(await page.findByRole("dialog"));
    await user.click(form.getByRole("button", { name: "Enregistrer" }));
    const alert = await form.findByRole("alert");
    expect(alert.textContent).toContain("Aucun environnement n'a le rôle dev");
    expect(within(alert).getByText("no environment holds projects")).toBeTruthy();
  });

  it("says which environment refused, and why", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const [local] = await client.listEnvironments();
    const refusing = { ...structuredClone(local!), name: "refusing-1", address: "agent@refusing-1" };
    mount(fakeClient({ environments: [local!, refusing] }), "#/groups/tools/edit");
    const form = within(await page.findByRole("dialog"));
    await user.click(form.getByRole("button", { name: "Enregistrer" }));
    const alert = await form.findByRole("alert");
    expect(alert.textContent).toContain("refusing-1 : des ateliers du groupe");
    expect(location.hash).toBe("#/groups/tools/edit");
    expect(await axeViolations()).toEqual([]);
  });

  it("gives the keys to delete before it closes", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/groups/tools/edit");
    const form = within(await page.findByRole("dialog"));
    await user.clear(form.getByLabelText(/contexte partagé/));
    await user.click(form.getByRole("button", { name: "Enregistrer" }));
    expect(await form.findByText("SHA256:made-up-tools-key")).toBeTruthy();
    expect(location.hash).toBe("#/groups/tools/edit");
  });
});
