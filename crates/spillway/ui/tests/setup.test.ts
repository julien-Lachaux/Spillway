import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient } from "../src/data/client";
import { CommandFailure } from "../src/failure";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

const main = () => within(document.querySelector("main")!);
const heading = (name: string) => page.findByRole("heading", { level: 1, name });
const button = (name: string | RegExp) => page.getByRole("button", { name });

it.each(["#/add-environment", "#/link-github", "#/new-project"])(
  "has no violation that axe can see without a browser on %s",
  async (hash) => {
    mount(fakeClient({ github: "octo-example" }), hash);
    await page.findByRole("heading", { level: 1 });
    await expect.poll(() => main().queryByText("Vérification du lien…")).toBeNull();
    expect(await axeViolations()).toEqual([]);
  },
);

describe("adding an environment", () => {
  async function tested(user: ReturnType<typeof userEvent.setup>, name: string, address: string) {
    await user.type(await page.findByLabelText(/^Nom/), name);
    await user.type(page.getByLabelText(/^Adresse/), address);
    // Enter is tested in a browser: the button is in the footer of the dialog, out of its form,
    // where the emulation of `user-event` does not look for it.
    await user.click(button("Tester la connexion"));
  }

  it("shows the fingerprint and adds nothing until it is confirmed", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const add = vi.spyOn(client, "addEnvironment");
    mount(client, "#/add-environment");
    await tested(user, "dev-9", "agent@dev-9");
    expect(await page.findByText("SHA256:made-up-fingerprint-of-dev-9")).toBeTruthy();
    const confirm = page.getByRole<HTMLInputElement>("checkbox", { name: /Cette empreinte/ });
    expect(confirm.checked).toBe(false);
    expect(button("Ajouter").getAttribute("aria-disabled")).toBe("true");
    await user.click(button("Ajouter"));
    expect(add).not.toHaveBeenCalled();
    expect(page.getByText(/Cochez d'abord/)).toBeTruthy();

    // With the keyboard only.
    confirm.focus();
    await user.keyboard(" ");
    button("Ajouter").focus();
    await user.keyboard("{Enter}");
    expect(await heading("dev-9")).toBeTruthy();
    expect(add).toHaveBeenCalledWith("dev-9", "agent@dev-9", "SHA256:made-up-fingerprint-of-dev-9");
  });

  it("has no password field", async () => {
    mount(fakeClient(), "#/add-environment");
    await page.findByLabelText(/^Nom/);
    expect(document.querySelector('input[type="password"]')).toBeNull();
  });

  it("shows where a bare name of the SSH configuration leads", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/add-environment");
    await tested(user, "dev-9", "dev-alias");
    expect(await page.findByText("agent@dev-alias.example.com, port 22")).toBeTruthy();
    expect(document.activeElement).toBe(page.getByRole("heading", { name: "Est-ce la bonne machine ?" }));
    expect(await axeViolations()).toEqual([]);
  });

  it.each([
    ["Dev 9", "agent@dev-9", /^Nom/, /lettres minuscules/],
    ["local", "agent@dev-9", /^Nom/, /désigne déjà ce poste/],
    ["dev-9", "", /^Adresse/, /Saisissez un alias/],
    ["dev-9", "agent@", /^Adresse/, /Saisissez un alias/],
    ["dev-9", "-oProxyCommand=id", /^Adresse/, /sans tiret au début/],
    ["dev-9", "dev-9:22", /^Adresse/, /sans port/],
  ])("tells at once that %j or %j is malformed, at its field", async (name, address, label, why) => {
    const user = userEvent.setup();
    const client = fakeClient();
    const probe = vi.spyOn(client, "probeEnvironment");
    mount(client, "#/add-environment");
    await user.type(await page.findByLabelText(/^Nom/), name);
    if (address) await user.type(page.getByLabelText(/^Adresse/), address);
    await user.click(button("Tester la connexion"));
    const alert = await page.findByRole("alert");
    expect(alert.textContent).toMatch(why);
    const field = page.getByLabelText(label);
    expect(field.getAttribute("aria-invalid")).toBe("true");
    expect(field.getAttribute("aria-describedby")!.split(" ")).toContain(alert.id);
    await expect.poll(() => document.activeElement).toBe(field);
    expect(probe).not.toHaveBeenCalled();
    expect(await axeViolations()).toEqual([]);

    await user.type(field, "x");
    expect(page.queryByRole("alert")).toBeNull();
  });

  it.each([
    ["dev-server-1", "agent@dev-9", /^Nom/, /déjà utilisé/],
    ["dev-9", "unknown", /^Adresse/, /Aucune machine ne porte ce nom/],
    ["dev-9", "agent@refused", /^Adresse/, /refuse la clé SSH/],
    ["dev-9", "agent@unreachable", null, /ne répond pas/],
    ["dev-9", "agent@empty", null, /n'y est pas installé/],
    ["dev-9", "agent@legacy", null, /ancien outil/],
  ])("says in French why %s at %s cannot be added", async (name, address, label, why) => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/add-environment");
    await tested(user, name, address);
    expect((await page.findByRole("alert")).textContent).toMatch(why);
    // What was typed stays, to be corrected or tried again.
    expect(page.getByLabelText<HTMLInputElement>(/^Adresse/).value).toBe(address);
    if (label) await expect.poll(() => document.activeElement).toBe(page.getByLabelText(label));
    expect(await axeViolations()).toEqual([]);
  });

  it("asks for one role at least, then asks the machine for those chosen", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const roles = vi.spyOn(client, "requestRoles");
    mount(client, "#/add-environment");
    const dev = await page.findByRole("checkbox", { name: /^Dev/ });
    expect(page.getByRole<HTMLInputElement>("checkbox", { name: /^Sensei/ }).disabled).toBe(true);
    await user.click(dev);
    await tested(user, "dev-9", "agent@dev-9");
    expect((await page.findByRole("alert")).textContent).toContain("au moins un rôle");
    await expect.poll(() => document.activeElement).toBe(page.getByRole("group", { name: "Rôles" }));

    await user.click(page.getByRole("checkbox", { name: /^Runner/ }));
    await user.click(button("Tester la connexion"));
    await user.click(await page.findByRole("checkbox", { name: /Cette empreinte/ }));
    await user.click(button("Ajouter"));
    // The server is a `dev` one already: that role goes only if the operator says so.
    await user.click(await page.findByRole("button", { name: "Remplacer les rôles" }));
    expect(await heading("dev-9")).toBeTruthy();
    expect(roles).toHaveBeenCalledWith("dev-9", ["runner"]);
  });

  it("keeps an environment whose roles were refused, and asks for them again", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const roles = vi.spyOn(client, "requestRoles").mockRejectedValueOnce(new CommandFailure("unreachable", "timed out"));
    const add = vi.spyOn(client, "addEnvironment");
    mount(client, "#/add-environment");
    await tested(user, "dev-9", "agent@dev-9");
    await user.click(await page.findByRole("checkbox", { name: /Cette empreinte/ }));
    await user.click(button("Ajouter"));
    expect(await page.findByRole("heading", { name: /dev-9 est ajouté, mais ses rôles/ })).toBeTruthy();
    expect((await page.findByRole("alert")).textContent).toContain("ne répond pas");
    expect(await axeViolations()).toEqual([]);
    await user.click(button("Redemander les rôles"));
    expect(await heading("dev-9")).toBeTruthy();
    expect(roles).toHaveBeenCalledTimes(2);
    expect(add).toHaveBeenCalledTimes(1);
  });

  it("forgets the confirmation when the machine is changed", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/add-environment");
    await tested(user, "dev-9", "agent@dev-9");
    await user.click(await page.findByRole("checkbox", { name: /Cette empreinte/ }));
    await user.click(button("Retour"));
    await user.click(button("Tester la connexion"));
    expect((await page.findByRole<HTMLInputElement>("checkbox", { name: /Cette empreinte/ })).checked).toBe(false);
  });

  it("says why a changed key is refused, and asks to test again", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    client.addEnvironment = () => Promise.reject(new CommandFailure("fingerprint_changed"));
    mount(client, "#/add-environment");
    await tested(user, "dev-9", "agent@dev-9");
    await user.click(await page.findByRole("checkbox", { name: /Cette empreinte/ }));
    await user.click(button("Ajouter"));
    expect((await page.findByRole("alert")).textContent).toContain("une autre clé que celle confirmée");
    expect(page.queryByRole("checkbox", { name: /Cette empreinte/ })).toBeNull();
    await vi.waitFor(() => expect(document.activeElement).toBe(button("Tester la connexion")));
  });

  it("offers to add an incompatible environment, with the reason, and asks it nothing", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const roles = vi.spyOn(client, "requestRoles");
    mount(client, "#/add-environment");
    await tested(user, "dev-9", "agent@outdated");
    expect(await page.findByRole("button", { name: "Ajouter quand même" })).toBeTruthy();
    expect(page.getByText(/toutes les actions resteront bloquées/)).toBeTruthy();
    await user.click(page.getByRole("checkbox", { name: /Cette empreinte/ }));
    await user.click(button("Ajouter quand même"));
    expect(await heading("dev-9")).toBeTruthy();
    expect(roles).not.toHaveBeenCalled();
  });

  it("shows what the machine says as text only", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    client.probeEnvironment = () => Promise.reject(new CommandFailure("unexpected_answer", "<img src=x>"));
    mount(client, "#/add-environment");
    await tested(user, "dev-9", "agent@dev-9");
    expect(await page.findByText("<img src=x>")).toBeTruthy();
    expect(document.querySelector("main img, [role=dialog] img")).toBeNull();
  });
});
