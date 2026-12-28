import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { fakeClient, type FakeData } from "../src/data/client";
import { CommandFailure } from "../src/failure";
import { axeViolations } from "./axe";
import { choose, mount, unmountAll } from "./mount";

// The delay between two looks at the key, and nothing else, is shortened.
beforeEach(() => {
  const wait = globalThis.setTimeout;
  vi.stubGlobal("setTimeout", (run: () => void, ms?: number) => wait(run, ms === 5000 ? 5 : ms));
});
afterEach(() => {
  unmountAll();
  vi.unstubAllGlobals();
});

type User = ReturnType<typeof userEvent.setup>;
const main = () => within(document.querySelector("main")!);
const dialog = () => within(page.getByRole("dialog"));
const press = async (user: User, name: string | RegExp) => user.click(await page.findByRole("button", { name }));
const linked = (data: Partial<FakeData> = {}) => fakeClient({ github: "octo-example", ...data });
const states = () =>
  within(main().getByRole("list", { name: "Étapes du déploiement" }))
    .getAllByRole("listitem")
    .map((item) => item.querySelector(".state")!.textContent);

/** To the checks of a new repository. */
async function toChecks(user: User, name = "demo-new"): Promise<void> {
  await user.type(await page.findByLabelText("Nom du projet"), `${name}{Enter}`);
  await page.findByRole("heading", { name: "Cloner sur quel environnement ?" });
  await press(user, "Continuer");
  await page.findByRole("heading", { name: "Vérifications avant de commencer" });
}

async function deploy(user: User, name?: string): Promise<void> {
  await toChecks(user, name);
  await press(user, "Décrire le projet");
  await press(user, "Passer, je le ferai plus tard");
}

describe("the form of a new project", () => {
  it("needs a linked account", async () => {
    mount(fakeClient(), "#/new-project");
    expect(await page.findByText("Compte GitHub requis.")).toBeTruthy();
    expect(dialog().getByRole("link", { name: "Lier un compte GitHub" })).toBeTruthy();
    expect(page.queryByLabelText("Nom du projet")).toBeNull();
  });

  it("ties a refused name to its field", async () => {
    const user = userEvent.setup();
    mount(linked(), "#/new-project");
    const name = await page.findByLabelText("Nom du projet");
    await user.type(name, "-Bad{Enter}");
    const why = await page.findByRole("alert");
    expect(name.getAttribute("aria-invalid")).toBe("true");
    expect(name.getAttribute("aria-describedby")?.split(" ")).toContain(why.id);
    expect(document.activeElement).toBe(name);
    await user.type(name, "x");
    expect(page.queryByRole("alert")).toBeNull();
  });

  it("creates nothing before every check passes, for the owner chosen", async () => {
    const user = userEvent.setup();
    const client = linked();
    const create = vi.spyOn(client, "createProject");
    const check = vi.spyOn(client, "checkProject");
    mount(client, "#/new-project");
    await choose(user, await page.findByLabelText("Propriétaire"), "acme (organisation)");
    await user.click(page.getByRole("radio", { name: /^Public/ }));
    expect(dialog().getByText(/secrets oubliés/)).toBeTruthy();
    await toChecks(user);
    expect(document.activeElement).toBe(page.getByRole("heading", { name: "Vérifications avant de commencer" }));
    expect(await page.findByText("Tout est prêt.")).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
    const wanted = { name: "demo-new", owner: "acme" };
    expect(check.mock.calls).toEqual(
      ["tools", "release", "git", "permission", "environment"].map((c) => [c, "local", wanted]),
    );
    await press(user, "Décrire le projet");
    await page.findByRole("heading", { name: /Décrivez votre projet/ });
    expect(create).not.toHaveBeenCalled();
    await press(user, "Passer, je le ferai plus tard");
    await expect.poll(() => document.title).toBe("Déploiement de acme/demo-new sur local · Spillway");
    expect(create).toHaveBeenCalledWith({ ...wanted, environment: "local", public: true, brief: false });
  });

  it("stops at what is missing, installs it, and goes on", async () => {
    const user = userEvent.setup();
    const client = linked({ refused: { tools: ["program_missing", "spillway-project"] } });
    const install = vi.spyOn(client, "installProjectTool");
    const check = vi.spyOn(client, "checkProject");
    mount(client, "#/new-project");
    await toChecks(user);
    expect((await page.findByRole("alert")).textContent).toBe("Il manque spillway-project sur ce poste.");
    expect(check).toHaveBeenCalledTimes(1);
    expect(page.queryByRole("button", { name: "Décrire le projet" })).toBeNull();
    expect(await axeViolations()).toEqual([]);
    await press(user, "Installer spillway-project");
    expect(await page.findByRole("button", { name: "Décrire le projet" })).toBeTruthy();
    expect(install).toHaveBeenCalledOnce();
  });

  it("checks again after a return in the middle of the checks", async () => {
    const user = userEvent.setup();
    const client = linked();
    const check = client.checkProject;
    let answer = () => {};
    const first = vi.spyOn(client, "checkProject").mockImplementationOnce(async (...asked) => {
      await new Promise<void>((resolve) => (answer = resolve));
      return check(...asked);
    });
    mount(client, "#/new-project");
    await toChecks(user);
    await expect.poll(() => first.mock.calls.length).toBe(1);
    await press(user, "Retour");
    await page.findByRole("heading", { name: "Cloner sur quel environnement ?" });
    await press(user, "Continuer");
    expect(await page.findByRole("button", { name: "Décrire le projet" })).toBeTruthy();
    // The answer to the checks that were left starts nothing more.
    const calls = first.mock.calls.length;
    answer();
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(first.mock.calls.length).toBe(calls);
    expect(page.getByRole("button", { name: "Décrire le projet" })).toBeTruthy();
  });

  it("copies the key of the workstation when GitHub refuses it", async () => {
    const user = userEvent.setup();
    const client = linked({ refused: { git: ["git_key_refused"] } });
    const open = vi.spyOn(client, "openGithubPage");
    mount(client, "#/new-project");
    await toChecks(user);
    await press(user, /^Copier la clé et ouvrir GitHub/);
    await expect.poll(() => open.mock.calls).toEqual([["ssh-key"]]);
    expect(await navigator.clipboard.readText()).toBe("ssh-ed25519 AAAAmade-up-workstation");
    client.workstationKey = async () => null;
    await press(user, /^Copier la clé et ouvrir GitHub/);
    expect(await page.findByText(/n'est pas dans le dossier .ssh/)).toBeTruthy();
    expect(open).toHaveBeenCalledOnce();
  });

  describe("when the workstation has no key it can use", () => {
    const SECRET = "correct horse battery";

    it("creates one, guides to GitHub, and checks again", async () => {
      const user = userEvent.setup();
      const client = linked({ refused: { git: ["git_key_missing"] } });
      const create = vi.spyOn(client, "createWorkstationKey");
      const open = vi.spyOn(client, "openGithubPage");
      mount(client, "#/new-project");
      await toChecks(user);
      await press(user, "Créer une clé SSH");
      expect(document.activeElement).toBe(await page.findByRole("heading", { name: "Créer la clé SSH de ce poste" }));
      expect(await axeViolations()).toEqual([]);

      // Enter does the same in a browser (e2e/main-button.spec.ts): jsdom only looks inside the form.
      const send = () => press(user, "Créer la clé");
      const first = page.getByLabelText<HTMLInputElement>("Phrase secrète");
      await user.type(first, "short");
      await send();
      const why = await page.findByText("Il faut 12 caractères au moins.");
      expect(first.getAttribute("aria-describedby")?.split(" ")).toContain(why.id);
      expect(document.activeElement).toBe(first);
      await user.clear(first);
      await user.type(first, SECRET);
      const second = page.getByLabelText<HTMLInputElement>("Répétez la phrase secrète");
      await user.type(second, "another");
      await send();
      expect(await page.findByText("Les deux phrases sont différentes.")).toBeTruthy();
      expect(document.activeElement).toBe(second);
      expect(create).not.toHaveBeenCalled();
      const show = page.getByRole("button", { name: "Afficher la phrase secrète" });
      expect(first.type).toBe("password");
      await user.click(show);
      expect([first.type, second.type, show.getAttribute("aria-pressed")]).toEqual(["text", "text", "true"]);
      await user.clear(second);
      await user.type(second, `${SECRET}`);
      await send();

      expect(document.activeElement).toBe(await page.findByRole("heading", { name: "Ajoutez la clé à votre compte GitHub" }));
      expect(create.mock.calls).toEqual([[SECRET]]);
      expect(document.body.innerHTML).not.toContain(SECRET);
      expect(await axeViolations()).toEqual([]);
      await press(user, /^Copier la clé et ouvrir GitHub/);
      const verify = await page.findByRole("button", { name: "J'ai ajouté la clé, vérifier" });
      expect(document.activeElement).toBe(verify);
      expect(open.mock.calls).toEqual([["ssh-key"]]);
      expect(await navigator.clipboard.readText()).toBe("ssh-ed25519 AAAAmade-up-workstation");
      await user.click(verify);
      expect(await page.findByRole("button", { name: "Décrire le projet" })).toBeTruthy();
    });

    it("creates one without a passphrase, and says what that allows", async () => {
      const user = userEvent.setup();
      const client = linked({ refused: { git: ["git_key_missing"] } });
      const create = vi.spyOn(client, "createWorkstationKey");
      mount(client, "#/new-project");
      await toChecks(user);
      await press(user, "Créer une clé SSH");
      await user.type(await page.findByLabelText("Phrase secrète"), "typed before");
      await user.click(page.getByRole("checkbox", { name: "Créer la clé sans phrase secrète" }));
      expect(page.queryByLabelText("Phrase secrète")).toBeNull();
      expect(page.getByText(/tout programme lancé sous votre compte, agents compris/).closest("[role=status]")).toBeTruthy();
      expect(await axeViolations()).toEqual([]);
      await press(user, "Créer la clé");
      await page.findByRole("heading", { name: "Ajoutez la clé à votre compte GitHub" });
      expect(create.mock.calls).toEqual([[undefined]]);
      // Left before it is added: GitHub refuses it for now.
      await press(user, "Retour");
      expect((await page.findByRole("alert")).textContent).toContain("GitHub refuse la clé SSH");
    });

    it("goes back to the checks when a file appeared, and stays when nothing can be written", async () => {
      const user = userEvent.setup();
      const client = linked({ refused: { git: ["git_key_missing"] } });
      client.createWorkstationKey = () => Promise.reject(new CommandFailure("key_not_written", "", "/home/me/.ssh"));
      mount(client, "#/new-project");
      await toChecks(user);
      await press(user, "Créer une clé SSH");
      await user.click(await page.findByRole("checkbox"));
      await press(user, "Créer la clé");
      expect((await page.findByRole("alert")).textContent).toContain("Rien n'a pu être écrit dans /home/me/.ssh");
      client.createWorkstationKey = () => Promise.reject(new CommandFailure("key_exists"));
      await press(user, "Créer la clé");
      expect(await page.findByRole("heading", { name: "Vérifications avant de commencer" })).toBeTruthy();
    });

    it("opens a locked one with its passphrase", async () => {
      const user = userEvent.setup();
      const client = linked({ refused: { git: ["git_key_locked", "/home/me/.ssh/id_ed25519"] } });
      mount(client, "#/new-project");
      await toChecks(user);
      await press(user, "Saisir la phrase secrète");
      expect(await page.findByText("/home/me/.ssh/id_ed25519")).toBeTruthy();
      const field = page.getByLabelText<HTMLInputElement>("Phrase secrète de la clé");
      await user.type(field, "{Enter}");
      expect(await page.findByText("Saisissez la phrase secrète.")).toBeTruthy();
      await user.type(field, "wrong{Enter}");
      expect(await page.findByText("Cette phrase n'ouvre pas la clé.")).toBeTruthy();
      expect([field.value, document.activeElement]).toEqual(["", field]);
      expect(await axeViolations()).toEqual([]);
      await user.type(field, "right{Enter}");
      expect(await page.findByRole("button", { name: "Décrire le projet" })).toBeTruthy();
    });

    it("finds a public key again, with a passphrase or not", async () => {
      const user = userEvent.setup();
      const client = linked({ refused: { git: ["git_key_no_public", "/home/me/.ssh/id_rsa"] } });
      const recover = vi.spyOn(client, "recoverWorkstationKey");
      mount(client, "#/new-project");
      await toChecks(user);
      await press(user, "Retrouver la clé publique");
      await press(user, "Retrouver la clé");
      expect(await page.findByText(/Clé publique retrouvée/)).toBeTruthy();
      expect(recover.mock.calls).toEqual([[undefined]]);
    });

    it("is asked for its passphrase by a deployment that is resumed", async () => {
      const user = userEvent.setup();
      const client = linked();
      const step = client.stepDeployment;
      let locked = true;
      client.stepDeployment = (...args) =>
        locked ? Promise.reject(new CommandFailure("git_key_locked", "", "/home/me/.ssh/id_ed25519")) : step(...args);
      const open = vi.spyOn(client, "openWorkstationKey").mockImplementation(async () => {
        locked = false;
      });
      mount(client, "#/new-project");
      await deploy(user);
      await press(user, "Saisir la phrase secrète");
      const field = await page.findByLabelText("Phrase secrète de la clé");
      expect(document.activeElement).toBe(field);
      expect(await axeViolations()).toEqual([]);
      await user.type(field, `${SECRET}{Enter}`);
      expect(await page.findByRole("heading", { name: /Ajoutez la clé de déploiement/ })).toBeTruthy();
      expect(open.mock.calls).toEqual([[SECRET]]);
    });
  });

  it.each([
    ["git", ["git_host_unknown"], "button", "Enregistrer les clés de GitHub"],
    ["git", ["git_identity_missing"], "link", "Ouvrir l'environnement local"],
    ["release", ["release_missing"], "link", "Voir les versions"],
    ["permission", ["app_not_installed", "octo"], "button", /^Ouvrir la page de l'app/],
    ["permission", ["app_cannot_create"], "button", /^Ouvrir les permissions de l'app/],
    ["permission", ["repository_exists", "octo/demo-new"], "link", "Lier ce dépôt"],
  ] as const)("offers what repairs %s: %s", async (check, why, role, name) => {
    const user = userEvent.setup();
    mount(linked({ refused: { [check]: [...why] } }), "#/new-project");
    await toChecks(user);
    expect(await page.findByRole(role, { name })).toBeTruthy();
  });

  it("says why the creation failed, and stays there", async () => {
    const user = userEvent.setup();
    const client = linked();
    client.createProject = () => Promise.reject(new CommandFailure("failed", "GitHub answered 500"));
    mount(client, "#/new-project");
    await deploy(user);
    expect((await page.findByRole("alert")).textContent).toContain("L'action a échoué");
    expect(page.getByText(/GitHub answered 500/)).toBeTruthy();
    expect(location.hash).toBe("#/brief/octo-example%2Fdemo-new");
  });

  it("offers no environment that cannot take it", async () => {
    const user = userEvent.setup();
    mount(linked(), "#/new-project/existing");
    await user.click(await page.findByRole("radio", { name: "Choisir acme/demo-docs" }));
    await press(user, "Continuer");
    const silent = await page.findByRole<HTMLInputElement>("radio", { name: /^dev-server-2/ });
    expect(silent.disabled).toBe(true);
    expect(page.getByRole<HTMLInputElement>("radio", { name: /^local/ }).checked).toBe(true);
    await press(user, "Retour");
    expect(page.getByRole<HTMLInputElement>("radio", { name: "Choisir acme/demo-docs" }).checked).toBe(true);
  });

  describe("when the environments are read again", () => {
    beforeEach(() => void vi.useFakeTimers({ toFake: ["Date"] }));
    afterEach(() => void vi.useRealTimers());

    /** Two environments that can take a project; `dev-server-1` is the one chosen. */
    async function chosen(user: User) {
      const client = linked();
      const local = (await client.listEnvironments()).find((e) => e.name === "local")!;
      let cut = false;
      client.listEnvironments = async () => [
        local,
        { ...local, name: "dev-server-1", ...(cut ? { status: "stale" as const, reason: "cut" } : {}) },
      ];
      const start = vi.spyOn(client, "startBrief");
      mount(client, "#/new-project");
      await user.type(await page.findByLabelText("Nom du projet"), "demo-new{Enter}");
      await user.click(await page.findByRole("radio", { name: /^dev-server-1/ }));
      const read = async (silent: boolean) => {
        cut = silent;
        vi.setSystemTime(Date.now() + 60_000);
        window.dispatchEvent(new Event("focus"));
        if (silent) await page.findByText(/^L'environnement choisi/);
        else await expect.poll(() => page.queryByText(/^L'environnement choisi/)).toBeNull();
      };
      return { start, read };
    }

    it("keeps the one chosen, and goes no further while it is silent", async () => {
      const user = userEvent.setup();
      const { read } = await chosen(user);
      await read(true);
      expect(page.getByRole<HTMLInputElement>("radio", { name: /^dev-server-1/ }).checked).toBe(true);
      expect(page.getByRole<HTMLInputElement>("radio", { name: /^local/ }).checked).toBe(false);
      expect(await axeViolations()).toEqual([]);
      await press(user, "Continuer");
      expect(page.getByRole("heading", { name: "Cloner sur quel environnement ?" })).toBeTruthy();
      await read(false);
      await press(user, "Continuer");
      expect(await page.findByRole("heading", { name: "Vérifications avant de commencer" })).toBeTruthy();
    });

    it("never starts on another one than the one that was checked", async () => {
      const user = userEvent.setup();
      const { start, read } = await chosen(user);
      await press(user, "Continuer");
      await page.findByText("Tout est prêt.");
      await read(true);
      await press(user, "Décrire le projet");
      expect(start).not.toHaveBeenCalled();
      await read(false);
      await press(user, "Décrire le projet");
      await expect.poll(() => start.mock.calls.map((call) => call[1])).toEqual(["dev-server-1"]);
    });
  });

  it("lists the repositories, and which have .spillway/", async () => {
    const user = userEvent.setup();
    const client = linked();
    const list = vi.spyOn(client, "githubRepositories").mockRejectedValueOnce(new Error("rate limit (failed)"));
    mount(client, "#/new-project/existing");
    expect((await page.findByRole("alert")).textContent).toContain("rate limit");
    await press(user, "Continuer");
    expect(page.getByText("Choisissez un dépôt dans la liste.")).toBeTruthy();
    await press(user, "Réessayer");
    const table = await page.findByRole("table", { name: "Dépôts accessibles" });
    const rows = within(table).getAllByRole("row").slice(1);
    expect(rows.map((r) => [...r.querySelectorAll("th, td")].slice(1).map((c) => c.textContent))).toEqual([
      ["acme/demo-api", "Privé", "Oui"],
      ["acme/demo-docs", "Public", "Non"],
      ["acme/demo-legacy", "Privé", "inconnu"],
    ]);
    expect(list).toHaveBeenCalledTimes(2);
    expect(await axeViolations()).toEqual([]);
  });

  it("is reached from the page of a project, with its repository", async () => {
    const user = userEvent.setup();
    const client = linked();
    const begin = vi.spyOn(client, "deployProject");
    mount(client, "#/projects/demo-api");
    await user.click(await page.findByRole("link", { name: "Déployer sur un environnement : acme/demo-api" }));
    await page.findByRole("heading", { name: "Cloner sur quel environnement ?" });
    await press(user, "Continuer");
    expect(await page.findByText(/le dépôt épingle déjà une version/)).toBeTruthy();
    await press(user, "Lancer le déploiement");
    await expect.poll(() => begin.mock.calls).toEqual([["local", "acme/demo-api"]]);
  });
});

describe("the deployment", () => {
  const guide = () => page.findByRole("heading", { level: 1, name: "Étape 3 sur 5 : Ajoutez la clé de déploiement" });
  const over = () => page.findByText(/est cloné sur local et son premier atelier tourne/);

  it("stops at the key, sees it added, and goes on once told to", async () => {
    const user = userEvent.setup();
    const client = linked();
    const open = vi.spyOn(client, "openGithubPage");
    mount(client, "#/new-project");
    await deploy(user);
    const title = await guide();
    await expect.poll(() => document.activeElement).toBe(title);
    expect(await axeViolations()).toEqual([]);
    expect(page.getByText("ssh-ed25519 AAAAmade-up")).toBeTruthy();
    const step = page.getByRole("list", { name: "Étapes" }).querySelector("[aria-current]");
    expect(step?.textContent).toContain("Clé de déploiement");
    await press(user, /^Copier la clé et ouvrir GitHub/);
    expect(open).toHaveBeenCalledWith("deploy-key", "octo-example/demo-new");
    expect(await navigator.clipboard.readText()).toBe("ssh-ed25519 AAAAmade-up");
    await press(user, "Continuer");
    await over();
    expect(states()).toEqual(Array(5).fill("Terminée"));
    expect(main().getByRole("progressbar").getAttribute("value")).toBe("5");
    expect(page.queryByRole("button", { name: "Abandonner le déploiement" })).toBeNull();
    expect(await axeViolations()).toEqual([]);
  });

  it("asks for the key again once its guide is left, and goes on alone after that", async () => {
    const user = userEvent.setup();
    mount(linked(), "#/new-project");
    await deploy(user);
    await guide();
    await press(user, "Quitter et reprendre plus tard");
    expect(page.getByText("Il manque une action de votre part.")).toBeTruthy();
    expect(states()).toEqual(["Terminée", "Terminée", "À vous", "En attente", "En attente"]);
    await press(user, "Ajouter la clé");
    await press(user, /^Copier la clé et ouvrir GitHub/);
    await user.keyboard("{Escape}");
    await over();
  });

  it("says when the key cannot write, and shows it again", async () => {
    const user = userEvent.setup();
    const client = linked();
    const run = client.stepDeployment;
    const key = { title: "spillway local", public_key: "ssh-ed25519 AAAAro", fingerprint: "SHA256:x", old_fingerprint: null };
    let readOnly = true;
    client.stepDeployment = async (environment, repository) => {
      const before = (await client.deployments()).find((d) => d.repository === repository)!;
      if (before.next === "clone" && readOnly) return { ...before, key, url: null, undecided: [], notes: [] };
      return run(environment, repository);
    };
    mount(client, "#/new-project");
    await deploy(user);
    await guide();
    await press(user, /^Copier la clé et ouvrir GitHub/);
    await press(user, "Continuer");
    expect(await page.findByText(/mais en lecture seule/)).toBeTruthy();
    readOnly = false;
    await press(user, /^Copier la clé et ouvrir GitHub/);
    await press(user, "Continuer");
    await over();
  });

  it("stops looking for a key that does not come", async () => {
    const user = userEvent.setup();
    const client = linked();
    const run = client.stepDeployment;
    let kept: Awaited<ReturnType<typeof run>> | undefined;
    const step = vi.spyOn(client, "stepDeployment").mockImplementation(async (...args) => {
      if (kept) return kept;
      const done = await run(...args);
      if (done.key) kept = done;
      return done;
    });
    mount(client, "#/new-project");
    await deploy(user);
    await guide();
    await press(user, /^Copier la clé et ouvrir GitHub/);
    expect(await page.findByText(/GitHub ne reconnaît pas cette clé/, {}, { timeout: 4000 })).toBeTruthy();
    const looks = step.mock.calls.length;
    await new Promise((done) => setTimeout(done, 60));
    expect(step).toHaveBeenCalledTimes(looks);
  });

  it("retries a failed step from where it is", async () => {
    const user = userEvent.setup();
    const client = linked();
    const create = vi.spyOn(client, "createProject");
    mount(client, "#/new-project");
    await deploy(user, "demo-flaky");
    await guide();
    await press(user, /^Copier la clé et ouvrir GitHub/);
    // The fake answers for the clone while the guide is open or once it is closed.
    await press(user, "Continuer");
    expect((await page.findByRole("alert")).textContent).toContain("cannot clone");
    expect(states()).toEqual(["Terminée", "Terminée", "Terminée", "Échec", "En attente"]);
    expect(await axeViolations()).toEqual([]);
    await press(user, "Réessayer l'étape 4");
    await over();
    expect(create).toHaveBeenCalledOnce();
  });

  it("is listed until it is over, resumed, or abandoned once confirmed", async () => {
    const user = userEvent.setup();
    const client = linked();
    const abandon = vi.spyOn(client, "abandonDeployment");
    mount(client, "#/new-project");
    await deploy(user);
    await guide();
    await press(user, "Quitter et reprendre plus tard");
    location.hash = "#/projects";
    await user.click(await page.findByRole("link", { name: "Reprendre octo-example/demo-new sur local" }));
    // The fake takes the key as added the second time.
    await over();

    await client.deployProject("local", "acme/demo-docs");
    location.hash = "#/projects";
    await press(user, "Abandonner acme/demo-docs sur local");
    const question = await page.findByRole("alertdialog");
    expect(abandon).not.toHaveBeenCalled();
    await user.click(within(question).getByRole("button", { name: "Abandonner" }));
    await expect.poll(() => main().queryByRole("heading", { name: "Déploiements incomplets" })).toBeNull();
    expect(abandon).toHaveBeenCalledWith("local", "acme/demo-docs");
  });

  it("gives the project to the orchestrator once deployed", async () => {
    const user = userEvent.setup();
    const client = linked();
    const assign = vi.spyOn(client, "assignProject").mockRejectedValueOnce(new CommandFailure("orchestrator_silent", "", "dev-server-2"));
    mount(client, "#/new-project");
    await deploy(user);
    await press(user, "Copier la clé et ouvrir GitHub");
    await press(user, "Continuer");
    // The deployment is done all the same.
    expect(await page.findByText("Déploiement terminé.")).toBeTruthy();
    expect((await page.findByRole("alert")).textContent).toContain("dev-server-2 ne répond pas");
    expect(await axeViolations()).toEqual([]);
    await press(user, "Confier à nouveau à l'orchestrateur");
    expect(await page.findByText(/L'orchestrateur de ce poste gère ce projet/)).toBeTruthy();
    expect(page.queryByRole("alert")).toBeNull();
    expect(assign.mock.calls).toEqual([["local", "octo-example/demo-new"], ["local", "octo-example/demo-new"]]);
  });

  it("ends without a workspace when the start command was left to decide later", async () => {
    const user = userEvent.setup();
    const client = linked();
    mount(client, "#/new-project");
    await deploy(user, "demo-undecided");
    await press(user, "Copier la clé et ouvrir GitHub");
    await press(user, "Continuer");
    expect(await page.findByText("Déploiement terminé.")).toBeTruthy();
    expect(main().getByText(/Il reste à décider .* workspace\.up\./)).toBeTruthy();
    expect(page.queryByText(/son premier atelier tourne/)).toBeNull();
    expect(page.queryByRole("alert")).toBeNull();
    expect(states()).toEqual(["Terminée", "Terminée", "Terminée", "Terminée", "En attente"]);
    expect(main().getByRole("progressbar").getAttribute("value")).toBe("4");
    expect(main().getByRole("link", { name: "Compléter la définition" }).getAttribute("href")).toBe(
      "#/brief/octo-example%2Fdemo-undecided",
    );
    expect(await axeViolations()).toEqual([]);
    // Nothing is left to resume.
    location.hash = "#/projects";
    await page.findByRole("heading", { level: 1, name: "Projets" });
    expect(main().queryByRole("heading", { name: "Déploiements incomplets" })).toBeNull();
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
    await deploy(user);
    await expect.poll(() => step.mock.calls.length).toBe(1);
    expect(states()[1]).toBe("En cours");
    location.hash = "#/projects";
    await page.findByRole("heading", { level: 1, name: "Projets" });
    release();
    await new Promise((done) => setTimeout(done, 100));
    expect(step).toHaveBeenCalledTimes(1);
  });

  it("says so when it is not in the list", async () => {
    mount(linked(), "#/deployment/local%2Facme%2Fnothing");
    expect(await page.findByText(/Ce déploiement n'est pas dans la liste/)).toBeTruthy();
  });
});
