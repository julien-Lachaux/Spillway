import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient } from "../src/data/client";
import { axeViolations } from "./axe";
import { choose, mount, unmountAll } from "./mount";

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
    await user.type(page.getByLabelText(/^Adresse/), `${address}{Enter}`);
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
    expect(main().getByText(/Cochez d'abord/)).toBeTruthy();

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

  it("forgets what was shown when the address changes", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/add-environment");
    await tested(user, "dev-9", "agent@dev-9");
    await user.click(await page.findByRole("checkbox", { name: /Cette empreinte/ }));
    await user.type(page.getByLabelText(/^Adresse/), "x");
    expect(page.queryByRole("checkbox", { name: /Cette empreinte/ })).toBeNull();
  });

  it("says why a changed key is refused, and asks to test again", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    client.addEnvironment = () => Promise.reject(new Error("fingerprint_changed"));
    mount(client, "#/add-environment");
    await tested(user, "dev-9", "agent@dev-9");
    await user.click(await page.findByRole("checkbox", { name: /Cette empreinte/ }));
    await user.click(button("Ajouter"));
    expect((await page.findByRole("alert")).textContent).toContain("fingerprint_changed");
    expect(page.queryByRole("checkbox", { name: /Cette empreinte/ })).toBeNull();
  });

  it("offers to add an incompatible environment, with the reason", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/add-environment");
    await tested(user, "dev-9", "agent@outdated");
    expect(await page.findByRole("button", { name: "Ajouter quand même" })).toBeTruthy();
    expect(main().getByText(/toutes les actions resteront bloquées/)).toBeTruthy();
  });

  it("shows what the machine says as text only", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    client.probeEnvironment = () => Promise.reject(new Error("<img src=x> (unreachable)"));
    mount(client, "#/add-environment");
    await tested(user, "dev-9", "agent@dev-9");
    expect((await page.findByRole("alert")).textContent).toContain("<img src=x>");
    expect(document.querySelector("main img")).toBeNull();
  });
});

describe("linking GitHub", () => {
  it("shows the code, then the account once it is typed", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/link-github");
    await user.click(await page.findByRole("button", { name: "Lier un compte" }));
    expect(await page.findByText("ABCD-1234")).toBeTruthy();
    expect(main().getByText("https://github.com/login/device")).toBeTruthy();
    expect(main().getByText(/En attente de la saisie/).getAttribute("role")).toBe("status");
    expect(await page.findByText("Compte lié : octo-example", {}, { timeout: 5000 })).toBeTruthy();
  });

  it("stops asking once the screen is left", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const poll = vi.spyOn(client, "pollGithubLink");
    mount(client, "#/link-github");
    await user.click(await page.findByRole("button", { name: "Lier un compte" }));
    await page.findByText("ABCD-1234");
    location.hash = "#/projects";
    await heading("Projets");
    await new Promise((done) => setTimeout(done, 1300));
    expect(poll).not.toHaveBeenCalled();
  });
});

describe("a new project", () => {
  it("needs a linked account", async () => {
    mount(fakeClient(), "#/new-project");
    expect(await page.findByText("Aucun compte GitHub n'est lié.")).toBeTruthy();
    expect(page.queryByRole("button", { name: "Déployer" })).toBeNull();
  });

  it("stops at the deploy key, then finishes once it is added", async () => {
    const user = userEvent.setup();
    const client = fakeClient({ github: "octo-example" });
    const create = vi.spyOn(client, "createProject");
    mount(client, "#/new-project");
    await user.type(await page.findByLabelText("Nom du dépôt"), "demo-new{Enter}");
    expect(await page.findByText("ssh-ed25519 AAAAmade-up")).toBeTruthy();
    expect(create).toHaveBeenCalledWith({ environment: "local", name: "demo-new", public: false });
    expect(main().getByRole("heading", { name: "Déploiements incomplets" })).toBeTruthy();
    await user.click(button("J'ai ajouté la clé : vérifier"));
    expect(await page.findByText("octo-example/demo-new est déployé sur local.")).toBeTruthy();
    expect(main().queryByRole("heading", { name: "Déploiements incomplets" })).toBeNull();
  });

  it("warns that a public repository is readable by all", async () => {
    const user = userEvent.setup();
    mount(fakeClient({ github: "octo-example" }), "#/new-project");
    await choose(user, await page.findByLabelText("Visibilité"), "Public");
    expect(main().getByText(/lisible par tous/)).toBeTruthy();
  });

  it("says why a deployment failed", async () => {
    const user = userEvent.setup();
    const client = fakeClient({ github: "octo-example" });
    client.deployProject = () => Promise.reject(new Error("protected branch (failed)"));
    mount(client, "#/new-project");
    await choose(user, await page.findByLabelText("Dépôt"), "Dépôt existant");
    await user.type(page.getByLabelText(/propriétaire/), "acme/demo{Enter}");
    expect((await page.findByRole("alert")).textContent).toContain("protected branch");
  });
});
