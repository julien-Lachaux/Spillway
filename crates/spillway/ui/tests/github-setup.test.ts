import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient, type DataClient, type FakeData } from "../src/data/client";
import type { GithubAccess } from "../src/data/types";
import { helpForError } from "../src/documentation/topics";
import { CommandFailure } from "../src/failure";
import { judge, pageOf } from "../src/github-setup";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

const good: GithubAccess = {
  account: "octo-example",
  repositories: 4,
  all: false,
  suspended: false,
  missing: [],
  creates: true,
};
const nothing = (more: Partial<FakeData> = {}) =>
  fakeClient({ githubApp: { client_id: null, from_variable: false }, access: [], ...more });
const button = (name: string | RegExp) => page.findByRole("button", { name });
const step = (name: string | RegExp) => page.findByRole("heading", { level: 1, name });
const said = (words: string | RegExp) => page.findByText(words, {}, { timeout: 4000 });

/** The flow, open from the configuration. */
async function start(client: DataClient, name = "Reprendre la configuration") {
  const user = userEvent.setup();
  mount(client, "#/configuration");
  await user.click(await button(name));
  await page.findByRole("dialog");
  return user;
}

describe("what the installations are worth", () => {
  it("needs one that is active and complete", () => {
    expect(judge([])).toEqual({ kind: "absent" });
    expect(judge([good])).toBeNull();
    expect(judge([{ ...good, suspended: true }])).toEqual({ kind: "suspended", account: "octo-example" });
    expect(judge([{ ...good, missing: ["contents"], creates: false }])).toEqual({
      kind: "missing",
      account: "octo-example",
      missing: ["contents", "repository_creation"],
    });
    // One is enough, and what GitHub does not say is no refusal.
    expect(judge([{ ...good, suspended: true }, { ...good, creates: null }])).toBeNull();
  });

  it("sends to the page where it is solved", () => {
    expect(pageOf({ kind: "absent" })).toBe("apps");
    expect(pageOf({ kind: "suspended", account: "a" })).toBe("installations");
    expect(pageOf({ kind: "missing", account: "a", missing: [] })).toBe("permissions");
  });
});

describe("the guided setup of GitHub", () => {
  it("goes from nothing to an installed app, and gives the focus back", async () => {
    const client = nothing();
    const opened = vi.spyOn(client, "openGithubPage");
    const user = await start(client, "Configurer GitHub");
    await step("Étape 1 sur 4 : Créez votre app GitHub");
    expect(await axeViolations()).toEqual([]);
    await user.click(await button(/Ouvrir le formulaire/));
    await user.click(await button("J'ai créé l'app"));

    await step("Étape 2 sur 4 : Collez le Client ID de l'app");
    await user.type(page.getByLabelText("Client ID"), " Iv1.mine {Enter}");
    await said("Client ID reconnu, Device Flow activé.");
    await user.click(await button("Continuer"));

    await step("Étape 3 sur 4 : Liez votre compte");
    await page.findAllByText("ABCD-1234");
    await user.click(await button(/Copier le code et ouvrir GitHub/));
    expect(await navigator.clipboard.readText()).toBe("ABCD-1234");
    await said(/En attente de votre autorisation/);
    await said(/Compte octo-example lié/);
    await user.click(await button("Continuer"));

    await user.click(await button(/Ouvrir vos apps/));
    await said("App installée sur 4 dépôts, permissions complètes.");
    expect(opened.mock.calls).toEqual([["new-app"], ["device"], ["apps"]]);
    expect(await axeViolations()).toEqual([]);
    await user.click(await button("Continuer"));
    await step("GitHub est prêt");
    expect(await axeViolations()).toEqual([]);
    await user.click(await button("Terminer"));
    const change = await button("Changer d'app");
    await expect.poll(() => document.activeElement).toBe(change);
    expect(page.queryByRole("dialog")).toBeNull();
  });

  it("says what is wrong with a client id, and keeps the focus on it", async () => {
    const client = nothing();
    const check = vi.spyOn(client, "checkGithubApp");
    const user = await start(client, "Configurer GitHub");
    await user.click(await button(/Ouvrir le formulaire/));
    await user.click(await button("J'ai créé l'app"));
    const field = await page.findByLabelText<HTMLInputElement>("Client ID");
    await user.click(await button("Vérifier"));
    await said("Collez d'abord le Client ID.");
    await user.type(field, "not an id{Enter}");
    await said(/ne ressemble pas à un Client ID/);
    expect(check).not.toHaveBeenCalled();
    expect(field.getAttribute("aria-invalid")).toBe("true");
    await user.clear(field);
    await user.type(field, "123456{Enter}");
    await said(/pas « App ID »/);
    await expect.poll(() => document.activeElement).toBe(field);
    check.mockRejectedValueOnce(new CommandFailure("device_flow_disabled", "off"));
    await user.click(await button("Réessayer"));
    await said(/Cochez « Enable Device Flow »/);
    // The words of the core are apart, and marked as English.
    expect(page.getByText("off").lang).toBe("en");
    expect(await axeViolations()).toEqual([]);
  });

  it("asks for a new code once the last one expired or was refused", async () => {
    const client = fakeClient();
    const poll = vi.spyOn(client, "pollGithubLink");
    const code = vi.spyOn(client, "startGithubLink");
    poll.mockRejectedValueOnce(new CommandFailure("code_expired"));
    const user = await start(client);
    await user.click(await button(/Copier le code/));
    await said(/Le code a expiré/);
    expect(code).toHaveBeenCalledTimes(1);
    await user.click(await button(/Copier le code/));
    // Opened again while it waits: the same code.
    await user.click(await button("Rouvrir la page"));
    await said(/Compte octo-example lié/);
    expect(code).toHaveBeenCalledTimes(2);
  });

  it.each([
    ["missing", /Aucun trousseau/, "is missing"],
    ["unavailable", /verrouillé ou ne répond pas/, "refused to keep"],
  ] as const)("shows no code when the keychain is %s, and says what to do", async (keychain, text, words) => {
    const client = fakeClient({ github: null, keychain });
    const opened = vi.spyOn(client, "openGithubPage");
    const user = await start(client);
    await user.click(await button(/Copier le code/));
    await said(text);
    await said(new RegExp(words));
    expect(opened).not.toHaveBeenCalled();
    expect(page.queryByText("ABCD-1234")).toBeNull();
    // The help knows this error.
    expect(helpForError(`keychain_${keychain}`)?.page).toBe("guide/troubleshooting");
    expect(await axeViolations()).toEqual([]);
  });

  it("resumes where it stopped, with what the installation lacks", async () => {
    const access = [{ ...good, missing: ["pull_requests"] }];
    const client = fakeClient({ github: "octo-example", access });
    const opened = vi.spyOn(client, "openGithubPage");
    const user = await start(client);
    await step("Étape 4 sur 4 : Choisissez les dépôts de Spillway");
    // The configuration behind says it too.
    const dialog = within(page.getByRole("dialog"));
    expect(await dialog.findByText(/il lui manque : « Pull requests » en écriture/)).toBeTruthy();
    const rail = within(page.getByRole("list", { name: "Étapes" })).getAllByRole("listitem");
    expect(rail.map((one) => one.textContent!.includes("Vérifiée"))).toEqual([true, true, true, false]);

    // The same lack is waited for; it is not said again until something changes.
    const asked = vi.spyOn(client, "githubAccess").mockResolvedValue(access);
    await user.click(await button(/Ouvrir les permissions/));
    expect(opened).toHaveBeenLastCalledWith("permissions");
    await expect.poll(() => asked.mock.calls.length, { timeout: 3000 }).toBeGreaterThan(0);
    expect(page.getByText("En attente de GitHub…")).toBeTruthy();
    asked.mockResolvedValue([{ ...good, creates: null }]);
    await said(/GitHub ne dit pas si elle peut créer un dépôt/);
  });

  it("stops waiting for the installation after 15 minutes, and looks again on demand", async () => {
    const client = fakeClient({ github: "octo-example", access: [] });
    const asked = vi.spyOn(client, "githubAccess").mockResolvedValue([]);
    const opened = vi.spyOn(client, "openGithubPage");
    const user = await start(client);
    await step(/Choisissez les dépôts/);
    vi.useFakeTimers({ toFake: ["Date"] });
    try {
      await user.click(await button(/Ouvrir vos apps/));
      await said("En attente de GitHub…");
      vi.setSystemTime(Date.now() + 15 * 60_000);
      await said(/Spillway a arrêté de vérifier/);
      expect(await axeViolations()).toEqual([]);
      const before = asked.mock.calls.length;
      await new Promise((done) => setTimeout(done, 1200));
      expect(asked).toHaveBeenCalledTimes(before);

      asked.mockResolvedValue([good]);
      await user.click(await button("Vérifier à nouveau"));
      await said("En attente de GitHub…");
      // The button is gone: the focus is on the one that stays.
      expect(document.activeElement).toBe(await button("Rouvrir la page"));
      await said(/App installée sur/);
      expect(opened).toHaveBeenCalledTimes(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it("stops asking once it is left, and goes back a step", async () => {
    const client = fakeClient();
    const poll = vi.spyOn(client, "pollGithubLink");
    const user = await start(client);
    await user.click(await button(/Copier le code/));
    await user.click(await button("← Étape précédente"));
    await step(/Collez le Client ID/);
    await said("Client ID reconnu, Device Flow activé.");
    await user.click(await button("Quitter et reprendre plus tard"));
    await expect.poll(() => page.queryByRole("dialog")).toBeNull();
    await new Promise((done) => setTimeout(done, 1200));
    expect(poll).not.toHaveBeenCalled();
  });

  it("says why a page could not be opened", async () => {
    const client = nothing();
    vi.spyOn(client, "openGithubPage").mockRejectedValue(new Error("no browser"));
    const user = await start(client, "Configurer GitHub");
    await user.click(await button(/Ouvrir le formulaire/));
    await said(/no browser/);
    expect(page.queryByRole("button", { name: "J'ai créé l'app" })).toBeNull();
  });
});

describe("the way into the setup", () => {
  it("starts over with another app", async () => {
    await start(fakeClient({ github: "octo-example" }), "Changer d'app");
    await step(/Créez votre app GitHub/);
  });

  it("cannot change an app set by the variable", async () => {
    const githubApp = { client_id: "Iv1.fixed", from_variable: true };
    mount(fakeClient({ github: "octo-example", githubApp }), "#/configuration");
    expect(await page.findByText(/SPILLWAY_GITHUB_CLIENT_ID/)).toBeTruthy();
    expect(page.queryByRole("button", { name: "Changer d'app" })).toBeNull();
  });

  it("is offered when the saved app cannot be read", async () => {
    const client = nothing();
    client.githubApp = () => Promise.reject(new Error("github.toml is refused (failed)"));
    mount(client, "#/link-github");
    expect((await page.findByRole("alert")).textContent).toContain("github.toml is refused");
    expect(await button("Configurer GitHub")).toBeTruthy();
  });

  it("goes on to the project from the first launch", async () => {
    const user = userEvent.setup();
    mount(fakeClient({ access: [] }), "#/welcome/2");
    await user.click(await button("Reprendre la configuration"));
    await user.click(await button(/Copier le code/));
    await said(/Compte octo-example lié/);
    await user.click(await button("Continuer"));
    await user.click(await button(/Ouvrir vos apps/));
    await said(/App installée sur/);
    await user.click(await button("Continuer"));
    await user.click(await button("Terminer"));
    await expect.poll(() => location.hash).toBe("#/welcome/3");
  });
});
