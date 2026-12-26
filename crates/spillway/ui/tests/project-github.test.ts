import { screen as page, waitFor, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient, type FakeData } from "../src/data/client";
import { CommandFailure } from "../src/failure";
import { axeViolations } from "./axe";
import { choose, mount, unmountAll } from "./mount";

afterEach(unmountAll);

const button = (name: string | RegExp) => page.findByRole("button", { name });
const rules = () => page.findByRole("region", { name: "Règles GitHub" });
const linked = (data: Partial<FakeData> = {}) => fakeClient({ github: "octo-example", ...data });
/** What the guide waits for before it asks GitHub again. */
const SOON = { timeout: 6000 };

describe("the GitHub rules of a project", () => {
  it("counts them, and shows those to correct, the worst first", async () => {
    mount(linked(), "#/projects/demo-site");
    const list = await page.findByRole("list", { name: "Règles à corriger" });
    expect(within(list).getAllByRole("button").map((b) => b.getAttribute("aria-label"))).toEqual([
      "Voir le détail de la règle Version tags",
      "Voir le détail de la règle Release branches",
      "Voir le détail de la règle Required reviews",
    ]);
    const section = await rules();
    expect(section.textContent).toContain("1 désactivée");
    expect(section.textContent).toContain("1 écart");
    expect(section.textContent).toContain("Voir les autres règles (2)");
    expect(section.textContent).toMatch(/Lues à \d\d:\d\d/);
    expect(await axeViolations()).toEqual([]);
  });

  it("sums a rule up under the pointer and the focus, until Escape", async () => {
    const user = userEvent.setup();
    mount(linked(), "#/projects/demo-site");
    const more = await button("Voir le détail de la règle Required reviews");
    const row = more.closest("li")!;
    const tip = () => row.querySelector(".ruleset-tip");
    expect(tip()).toBeNull();
    await user.hover(row);
    expect(tip()!.textContent).toContain("manque spillway/review-security");
    // The same words are the description of the button.
    expect(document.getElementById(more.getAttribute("aria-describedby")!)!.textContent).toContain("manque spillway/review-security");
    await user.keyboard("{Escape}");
    expect(tip()).toBeNull();
    await user.hover(row.querySelector("strong")!);
    await user.unhover(row);
    expect(tip()).toBeNull();
  });

  it("compares a rule point by point, then checks it again once corrected", async () => {
    const user = userEvent.setup();
    const client = linked();
    const open = vi.spyOn(client, "openRepositoryPage");
    mount(client, "#/projects/demo-site");
    await user.click(await button("Voir le détail de la règle Required reviews"));
    const dialog = await page.findByRole("dialog", { name: "Required reviews" });
    const line = within(dialog).getByRole("rowheader", { name: "Revues exigées par Spillway" }).closest("tr")!;
    expect(line.textContent).toContain("manque spillway/review-security");
    const own = within(dialog).getByRole("rowheader", { name: "Contrôles du projet" }).closest("tr")!;
    expect(own.textContent).toContain("build, unit");
    expect(own.textContent).toContain("Non comparé");
    expect(within(dialog).getByRole("rowheader", { name: "Qui peut la contourner" }).closest("tr")!.textContent).toContain(
      "Non lisible par Spillway",
    );
    expect(await axeViolations()).toEqual([]);
    await user.click(within(dialog).getByRole("button", { name: /^Vérifier à nouveau/ }));
    await within(dialog).findByText("Rien n'a changé sur GitHub.");
    await user.click(within(dialog).getByRole("button", { name: /^Ouvrir la règle sur GitHub/ }));
    expect(open).toHaveBeenCalledWith("acme/demo-site", { rule: 102 });
    await user.click(within(dialog).getByRole("button", { name: /^Vérifier à nouveau/ }));
    await within(dialog).findByText("Règle conforme.");
    await user.click(within(dialog).getByRole("button", { name: "Fermer" }));
    // It moved among the others, that are folded.
    await waitFor(() => expect(document.activeElement!.textContent).toContain("Voir les autres règles (3)"));
  });

  it("writes the file of a missing rule before it opens GitHub", async () => {
    const user = userEvent.setup();
    const client = linked();
    const write = vi.spyOn(client, "writeRuleFiles");
    const open = vi.spyOn(client, "openRepositoryPage");
    mount(client, "#/projects/demo-site");
    const more = await button("Voir le détail de la règle Release branches");
    await user.click(more);
    const dialog = await page.findByRole("dialog");
    await user.click(within(dialog).getByRole("button", { name: /^Enregistrer le fichier et ouvrir GitHub/ }));
    await within(dialog).findByText(/spillway-demo-site-release-branches\.json/);
    expect(write).toHaveBeenCalledWith("acme/demo-site", ["Release branches"]);
    expect(open).toHaveBeenCalledWith("acme/demo-site", "rules");
    await user.keyboard("{Escape}");
    await waitFor(() => expect(document.activeElement).toBe(more));
  });

  it("never shows an old reading as compliant", async () => {
    const user = userEvent.setup();
    const client = linked();
    mount(client, "#/projects/demo-api");
    const section = await rules();
    await within(section).findByText("2 conformes");
    client.repositorySettings = () => Promise.reject(new CommandFailure("failed", "timed out"));
    await user.click(within(section).getByRole("button", { name: "Vérifier les règles GitHub" }));
    await within(section).findByText("2 non vérifiées");
    expect(section.textContent).toContain("GitHub injoignable, dernière lecture à");
    expect(section.textContent).not.toContain("2 conformes");
    expect(within(section).getByText(/timed out/).lang).toBe("en");
  });

  it("offers a template to a project that expects none", async () => {
    const user = userEvent.setup();
    mount(linked(), "#/projects/demo-lib");
    const section = await rules();
    await within(section).findByText("Ce projet ne dit pas quelles règles il attend.");
    expect(section.textContent).toContain("1 règle lue sur GitHub : main-lock.");
    await user.click(within(section).getByRole("button", { name: "Déclarer les règles attendues" }));
    const copy = vi.spyOn(navigator.clipboard, "writeText");
    await user.click(await button("Copier le modèle"));
    expect(copy.mock.calls[0]![0]).toContain('branches = ["main"]');
    await page.findByText(/^Modèle copié/);
    expect(await axeViolations()).toEqual([]);
  });

  it("says why the rules could not be read", async () => {
    mount(linked(), "#/projects/tools%2Fdemo-cli");
    expect((await rules()).textContent).toBeTruthy();
    await page.findByText(/L'offre GitHub de ce compte ne propose pas les règles/);
  });

  it("asks for a linked account, and for nothing else", async () => {
    const client = fakeClient();
    const check = vi.spyOn(client, "checkKey");
    mount(client, "#/projects/demo-site");
    const section = await rules();
    expect(await within(section).findByRole("link", { name: "Lier un compte GitHub" })).toBeTruthy();
    expect(page.queryByRole("button", { name: "Terminer les réglages" })).toBeNull();
    expect(check).not.toHaveBeenCalled();
  });

  it("raises an issue once the page is read", async () => {
    const user = userEvent.setup();
    mount(linked(), "#/projects/demo-site");
    await page.findByRole("list", { name: "Règles à corriger" });
    await user.click(page.getByRole("link", { name: /^Notifications/ }));
    await page.findByText("3 règles GitHub à corriger : demo-site");
    expect(page.getByText(/Version tags \(désactivée\)/)).toBeTruthy();
  });
});

describe("the settings of the repository", () => {
  it("are finished one step at a time, then leave the page", { timeout: 20000 }, async () => {
    const user = userEvent.setup();
    const client = linked();
    const write = vi.spyOn(client, "writeRuleFiles");
    mount(client, "#/projects/demo-site");
    const card = await page.findByRole("region", { name: "Réglages du dépôt sur GitHub" });
    await within(card).findByText("2 sur 4 vérifiés");
    await user.click(within(card).getByRole("button", { name: "Terminer les réglages" }));

    // What is done is not asked again.
    await page.findByRole("heading", { name: /Étape 3 sur 4 : Mettez les règles en place/ });
    expect(await axeViolations()).toEqual([]);
    await user.click(await button(/^Enregistrer le fichier et ouvrir GitHub/));
    expect(write).toHaveBeenCalledWith("acme/demo-site", ["Release branches"]);
    await page.findByText(/spillway-demo-site-release-branches\.json/);
    await page.findByText("Toutes les règles attendues sont conformes.", {}, SOON);
    await user.click(await button("Continuer"));

    await page.findByRole("heading", { name: /Choisissez la branche par défaut/ });
    expect(page.getByText(/Le projet attend develop, GitHub utilise main/)).toBeTruthy();
    await user.click(await button(/^Ouvrir les réglages du dépôt/));
    await page.findByText("Branche par défaut conforme.", {}, SOON);
    await user.click(await button("Continuer"));

    await page.findByRole("heading", { name: "Le dépôt est réglé" });
    await user.click(await button("Terminer"));
    await page.findByText("Réglages du dépôt vérifiés.");
    expect(page.queryByRole("region", { name: "Réglages du dépôt sur GitHub" })).toBeNull();
    await waitFor(() => expect(document.activeElement!.getAttribute("aria-label")).toBe("Vérifier les règles GitHub"));
  });

  it("go on without the rules when the plan has none", { timeout: 20000 }, async () => {
    const user = userEvent.setup();
    mount(linked(), "#/projects/tools%2Fdemo-cli");
    await user.click(await button("Terminer les réglages"));
    await page.findByRole("heading", { name: /Donnez accès au dépôt/ });
    await user.click(await button(/^Ouvrir la page de l'app/));
    await page.findByText("L'app a accès à acme/demo-cli.", {}, SOON);
    await user.click(await button("Continuer"));
    await user.click(await button("Continuer"));
    await user.click(await button("Continuer sans les règles"));
    await user.click(await button("Continuer"));
    await page.findByRole("heading", { name: "Le dépôt est réglé" });
    expect(page.getByText(/^Les règles ne sont pas vérifiées/)).toBeTruthy();
    expect(page.queryByText("Toutes les règles attendues sont conformes.")).toBeNull();
  });

  it("show the key GitHub refuses, and test it again", { timeout: 20000 }, async () => {
    const user = userEvent.setup();
    const client = linked();
    let state: "revoked" | "active" = "revoked";
    client.checkKey = async (name) => (name === "local" ? "active" : state);
    const show = vi.spyOn(client, "showKey");
    const open = vi.spyOn(client, "openGithubPage").mockImplementation(async () => void (state = "active"));
    mount(client, "#/projects/demo-api");
    await user.click(await button("Terminer les réglages"));
    await page.findByRole("heading", { name: /Ajoutez la clé de déploiement/ });
    await page.findByText("ssh-ed25519 AAAAmade-up");
    expect(show).toHaveBeenCalledWith("dev-server-1", "demo-api");
    await user.click(await button(/^Copier la clé et ouvrir GitHub/));
    expect(open).toHaveBeenCalledWith("deploy-key", "acme/demo-api");
    await page.findByText("Les clés des environnements joignables sont actives.", {}, SOON);
  });

  it("stop asking GitHub once the guide is left", async () => {
    const user = userEvent.setup();
    const client = linked();
    client.openRepositoryPage = () => Promise.resolve();
    mount(client, "#/projects/demo-site");
    await user.click(await button("Terminer les réglages"));
    await user.click(await button(/^Enregistrer le fichier et ouvrir GitHub/));
    await page.findByText(/Lecture des règles sur GitHub/);
    const read = vi.spyOn(client, "repositorySettings");
    await user.click(await button("Quitter et reprendre plus tard"));
    await waitFor(() => expect(document.activeElement!.textContent).toBe("Terminer les réglages"));
    await new Promise((done) => setTimeout(done, 2300));
    expect(read).not.toHaveBeenCalled();
  });
});

describe("the group of a project", () => {
  it("changes, and the page follows the new identifier", async () => {
    const user = userEvent.setup();
    const client = linked();
    const regroup = vi.spyOn(client, "regroupProject");
    mount(client, "#/projects/tools%2Fdemo-cli");
    await user.click(await button("Changer de groupe"));
    const dialog = await page.findByRole("dialog", { name: "Groupe de tools/demo-cli" });
    const apply = within(dialog).getByRole("button", { name: "Appliquer" });
    expect(apply.getAttribute("aria-disabled")).toBe("true");
    expect(await axeViolations()).toEqual([]);
    await choose(user, within(dialog).getByRole("combobox"), "Aucun groupe");
    await user.click(apply);
    expect(regroup).toHaveBeenCalledWith("tools/demo-cli", null);
    await page.findByRole("heading", { level: 1, name: "demo-cli" });
    expect(location.hash).toBe("#/projects/demo-cli");
    await page.findByText("Groupe enregistré.");
  });

  it("names every environment that kept the new group", async () => {
    const user = userEvent.setup();
    const client = linked();
    client.regroupProject = () => Promise.reject(new CommandFailure("half_moved", "moved", "local, dev-2"));
    mount(client, "#/projects/tools%2Fdemo-cli");
    await user.click(await button("Changer de groupe"));
    const dialog = await page.findByRole("dialog");
    await choose(user, within(dialog).getByRole("combobox"), "Aucun groupe");
    await user.click(within(dialog).getByRole("button", { name: "Appliquer" }));
    expect((await within(dialog).findByRole("alert")).textContent).toContain("impossible sur : local, dev-2.");
  });

  it("says why it cannot change, and asks nothing", async () => {
    const user = userEvent.setup();
    const client = linked();
    const regroup = vi.spyOn(client, "regroupProject");
    mount(client, "#/projects/demo-site");
    await user.click(await button("Changer de groupe"));
    const dialog = await page.findByRole("dialog");
    expect(dialog.textContent).toContain("Refusé tant que");
    await choose(user, within(dialog).getByRole("combobox"), "tools");
    await user.click(within(dialog).getByRole("button", { name: "Appliquer" }));
    expect(regroup).not.toHaveBeenCalled();
  });
});

describe("the summary of a project", () => {
  it("has the visibility and the mode of the agents", async () => {
    mount(linked(), "#/projects/demo-site");
    await page.findByText("Conteneur");
    await waitFor(() => expect(document.querySelector(".summary")!.textContent).toContain("Privé"));
  });

  it("names each mode of the agents a clone says, and one it does not know", async () => {
    for (const [mode, name] of [["sandbox", "Sandbox"], ["unknown", "Mode inconnu"]] as const) {
      // Without GitHub, what a clone says is all there is.
      const client = fakeClient();
      const read = client.projectAgents.bind(client);
      client.projectAgents = async (...of) => ({ ...(await read(...of)), mode });
      mount(client, "#/projects/demo-site");
      await page.findByText(name);
      unmountAll();
    }
  });

  it("is told of a refused key in the list", async () => {
    const client = linked();
    const issue = { id: "k", severity: "warning", environment: "dev-server-1", named: true, since: "2026-12-26T08:00:00Z", read: false, type: "key-revoked", project: "demo-api" } as const;
    client.attention = () => Promise.resolve([issue]);
    mount(client, "#/projects");
    await page.findByText("Clé révoquée sur dev-server-1");
  });
});
