import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient } from "../src/data/client";
import { axeViolations } from "./axe";
import { choose, mount, unmountAll } from "./mount";

afterEach(unmountAll);

const main = () => within(document.querySelector("main")!);
const button = (name: string | RegExp) => page.getByRole("button", { name });
const linked = () => fakeClient({ github: "octo-example" });
/** The state of each step, in order. */
const states = () =>
  within(main().getByRole("list", { name: "Étapes du déploiement" }))
    .getAllByRole("listitem")
    .map((item) => item.querySelector(".state")!.textContent);

async function deploy(user: ReturnType<typeof userEvent.setup>, name: string) {
  await user.type(await page.findByLabelText("Nom du dépôt"), `${name}{Enter}`);
}

describe("the deployment screen", () => {
  it("shows one state per step", async () => {
    const user = userEvent.setup();
    mount(linked(), "#/new-project");
    await deploy(user, "demo-new");
    await page.findByText("ssh-ed25519 AAAAmade-up");
    expect(states()).toEqual(["faite", "clé à ajouter", "à faire", "à faire"]);
    expect(main().getByRole("progressbar", { name: "Progression du déploiement" }).getAttribute("value")).toBe("1");
    expect(main().queryByLabelText("Nom du dépôt")).toBeNull();
    await user.click(button("J'ai ajouté la clé : vérifier"));
    await page.findByText("octo-example/demo-new est déployé sur local.");
    expect(states()).toEqual(["faite", "faite", "faite", "faite"]);
    expect(page.queryByRole("button", { name: "Abandonner" })).toBeNull();
  });

  it("retries a failed step alone, then goes on when asked", async () => {
    const user = userEvent.setup();
    const client = linked();
    const step = vi.spyOn(client, "stepDeployment");
    const begin = vi.spyOn(client, "createProject");
    mount(client, "#/new-project");
    await deploy(user, "demo-flaky");
    await user.click(await page.findByRole("button", { name: "J'ai ajouté la clé : vérifier" }));
    expect((await page.findByRole("alert")).textContent).toContain("cannot clone");
    expect(states()).toEqual(["faite", "faite", "en échec", "à faire"]);
    expect(await axeViolations()).toEqual([]);

    step.mockClear();
    await user.click(await page.findByRole("button", { name: "Réessayer cette étape" }));
    expect(await page.findByText("L'étape a réussi.")).toBeTruthy();
    expect(step).toHaveBeenCalledTimes(1);
    expect(begin).toHaveBeenCalledTimes(1);
    expect(states()).toEqual(["faite", "faite", "faite", "à faire"]);

    await user.click(await page.findByRole("button", { name: "Continuer le déploiement" }));
    expect(await page.findByText("octo-example/demo-flaky est déployé sur local.")).toBeTruthy();
  });

  it("abandons a deployment once confirmed, and resumes one", async () => {
    const user = userEvent.setup();
    const client = linked();
    const abandon = vi.spyOn(client, "abandonDeployment");
    mount(client, "#/new-project");
    await deploy(user, "demo-new");
    await page.findByText("ssh-ed25519 AAAAmade-up");

    // Leaving and coming back: it is listed, and resumed where it stopped.
    location.hash = "#/projects";
    await page.findByRole("heading", { level: 1, name: "Projets" });
    location.hash = "#/new-project";
    await user.click(
      await page.findByRole("button", { name: "Reprendre octo-example/demo-new sur local" }),
    );
    await page.findByText("octo-example/demo-new est déployé sur local.");

    await deploy(user, "demo-other");
    await user.click(await page.findByRole("button", { name: "Abandonner" }));
    const question = await page.findByRole("alertdialog");
    expect(question.textContent).toContain("demo-other");
    expect(abandon).not.toHaveBeenCalled();
    await user.click(within(question).getByRole("button", { name: "Abandonner" }));
    await expect.poll(() => main().queryByRole("heading", { name: "Déploiements incomplets" })).toBeNull();
    expect(abandon).toHaveBeenCalledWith("local", "octo-example/demo-other");
  });

  it("starts no further step once the screen is left", async () => {
    const user = userEvent.setup();
    const client = linked();
    const run = client.stepDeployment;
    let release = () => {};
    const step = vi.spyOn(client, "stepDeployment").mockImplementation(async (...args) => {
      await new Promise<void>((done) => (release = done));
      return run(...args);
    });
    mount(client, "#/new-project");
    await deploy(user, "demo-new");
    await expect.poll(() => step.mock.calls.length).toBe(1);
    expect(states()[0]).toBe("en cours");
    location.hash = "#/projects";
    await page.findByRole("heading", { level: 1, name: "Projets" });
    release();
    await new Promise((done) => setTimeout(done, 100));
    expect(step).toHaveBeenCalledTimes(1);
  });

  it("lists the repositories, and which have .spillway/", async () => {
    const user = userEvent.setup();
    const client = linked();
    const begin = vi.spyOn(client, "deployProject");
    mount(client, "#/new-project");
    await choose(user, await page.findByLabelText("Dépôt"), "Dépôt existant");
    const table = await page.findByRole("table", { name: "Dépôts accessibles" });
    const rows = within(table).getAllByRole("row").slice(1);
    expect(rows.map((r) => [...r.querySelectorAll("th, td")].slice(1).map((c) => c.textContent))).toEqual([
      ["acme/demo-api", "Privé", "Oui"],
      ["acme/demo-docs", "Public", "Non"],
      ["acme/demo-legacy", "Privé", "inconnu"],
    ]);
    expect(await axeViolations()).toEqual([]);
    // With the keyboard only.
    page.getByRole("radio", { name: "Choisir acme/demo-docs" }).focus();
    await user.keyboard(" ");
    expect(page.getByLabelText<HTMLInputElement>(/propriétaire\/dépôt/).value).toBe("acme/demo-docs");
    button("Déployer").focus();
    await user.keyboard("{Enter}");
    await page.findByText("ssh-ed25519 AAAAmade-up");
    expect(begin).toHaveBeenCalledWith("local", "acme/demo-docs");
  });

  it("says why the repositories cannot be read, and reads them again", async () => {
    const user = userEvent.setup();
    const client = linked();
    const list = vi.spyOn(client, "githubRepositories").mockRejectedValueOnce(new Error("rate limit (failed)"));
    mount(client, "#/new-project");
    await choose(user, await page.findByLabelText("Dépôt"), "Dépôt existant");
    expect((await page.findByRole("alert")).textContent).toContain("rate limit");
    await user.click(button("Réessayer"));
    expect(await page.findByRole("table", { name: "Dépôts accessibles" })).toBeTruthy();
    expect(list).toHaveBeenCalledTimes(2);
  });

  it("is reached from the page of a project, with its repository", async () => {
    const user = userEvent.setup();
    mount(linked(), "#/projects/demo-api");
    await user.click(await page.findByRole("link", { name: "Déployer sur un environnement : acme/demo-api" }));
    expect((await page.findByLabelText<HTMLInputElement>(/propriétaire\/dépôt/)).value).toBe("acme/demo-api");
  });
});

describe("the GitHub section of the configuration", () => {
  it("unlinks only once confirmed, and says how to revoke", async () => {
    const user = userEvent.setup();
    const client = linked();
    const unlink = vi.spyOn(client, "unlinkGithub");
    mount(client, "#/configuration");
    expect(await page.findByText("Compte lié : octo-example")).toBeTruthy();
    await user.click(button("Délier le compte GitHub"));
    const question = await page.findByRole("alertdialog");
    await user.click(within(question).getByRole("button", { name: "Annuler" }));
    expect(unlink).not.toHaveBeenCalled();

    await user.click(button("Délier le compte GitHub"));
    await user.click(within(await page.findByRole("alertdialog")).getByRole("button", { name: "Délier le compte GitHub" }));
    expect(await page.findByText("Aucun compte GitHub n'est lié.")).toBeTruthy();
    expect(main().getByText(/Authorized GitHub Apps/)).toBeTruthy();
    expect(page.queryByRole("button", { name: "Délier le compte GitHub" })).toBeNull();
    expect(unlink).toHaveBeenCalledTimes(1);
    expect(await axeViolations()).toEqual([]);
  });

  it("offers to erase a link that no longer works", async () => {
    const client = linked();
    client.githubStatus = () => Promise.reject(new Error("link again (failed)"));
    mount(client, "#/configuration");
    expect((await page.findByRole("alert")).textContent).toContain("link again");
    expect(button("Délier le compte GitHub")).toBeTruthy();
  });
});
