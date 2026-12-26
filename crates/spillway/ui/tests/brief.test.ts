import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient, type FakeData } from "../src/data/client";
import { CommandFailure } from "../src/failure";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

type User = ReturnType<typeof userEvent.setup>;
const REPOSITORY = "acme/demo-new";
const HASH = "#/brief/acme%2Fdemo-new";
const IDEA = "Une application pour prendre des notes.";
const SECRET = `ghp_${"a1B2".repeat(9)}`;
const DEFINITION = {
  schema_version: 1,
  project: { name: "demo-new", surfaces: ["ui"] },
  languages: ["TypeScript"],
  workspace: { up: "to-be-decided" },
  tests: { unit: { command: ["pnpm", "test"] } },
  open_questions: [{ question: "Lisible hors connexion ?" }],
};
const ANSWER = JSON.stringify(DEFINITION);

const linked = (data: Partial<FakeData> = {}) => fakeClient({ github: "octo-example", ...data });
const press = async (user: User, name: string | RegExp) => user.click(await page.findByRole("button", { name }));
const title = (name: string) => page.findByRole("heading", { level: 1, name: new RegExp(name) });
/** Pasted: brackets are keys for `type`. */
async function fill(user: User, label: string, value: string): Promise<void> {
  const field = await page.findByLabelText(label);
  await user.clear(field);
  await user.click(field);
  await user.paste(value);
}

/** A creation whose checks passed. */
async function begin(client = linked(), isPublic = false) {
  const user = userEvent.setup();
  await client.startBrief(REPOSITORY, "local", isPublic);
  mount(client, HASH);
  await title("Décrivez votre projet");
  return { user, client };
}
async function toAnswer(user: User): Promise<void> {
  await fill(user, "Texte de départ", IDEA);
  await press(user, "Continuer");
  await press(user, "Copier le prompt et votre texte");
  await press(user, "J'ai la réponse du modèle");
  await title("Collez la réponse du modèle");
}
async function toPoints(user: User): Promise<void> {
  await toAnswer(user);
  await fill(user, "Réponse du modèle", ANSWER);
  await press(user, "Vérifier la réponse");
  await press(user, "Continuer");
  await title("Décidez ce qui reste ouvert");
}

describe("a project described before it is created", () => {
  it("goes from the idea to the repository, with nothing created before the end", async () => {
    const { user, client } = await begin();
    const create = vi.spyOn(client, "createProject");
    await expect.poll(async () => document.activeElement).toBe(await title("Décrivez votre projet"));
    expect(await axeViolations()).toEqual([]);

    await fill(user, "Texte de départ", IDEA);
    await press(user, "Continuer");
    expect(document.activeElement).toBe(await title("Étape 2 sur 5 : Donnez ce prompt à un modèle"));
    expect(await axeViolations()).toEqual([]);
    await press(user, "Copier le prompt et votre texte");
    const next = await page.findByRole("button", { name: "J'ai la réponse du modèle" });
    await expect.poll(() => document.activeElement).toBe(next);
    expect(await navigator.clipboard.readText()).toContain(`## Starting prompt\n\n${IDEA}`);

    await user.click(next);
    await fill(user, "Réponse du modèle", ANSWER);
    expect(page.queryByRole("button", { name: "Continuer" })).toBeNull();
    await press(user, "Vérifier la réponse");
    expect(await page.findByText(/Réponse valide\. 2 points restent à décider par vous\./)).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
    await press(user, "Continuer");

    await title("Décidez ce qui reste ouvert");
    const up = page.getByRole("group", { name: "Quelle commande lance l'application ?" });
    await user.type(within(up).getByLabelText("Votre réponse"), "pnpm dev");
    const asked = page.getByRole("group", { name: "Lisible hors connexion ?" });
    await user.click(within(asked).getByRole("checkbox", { name: "Décider plus tard" }));
    expect(within(asked).getByLabelText<HTMLInputElement>("Votre réponse").disabled).toBe(true);
    expect(await axeViolations()).toEqual([]);
    await press(user, "Continuer");

    await title("Voici vos agents");
    const agents = within(page.getByRole("table", { name: "Agents déduits" }));
    expect(agents.getByRole("row", { name: /Développeur back.*Désactivé/ })).toBeTruthy();
    expect(page.getByText("pnpm dev")).toBeTruthy();
    expect(page.getByText(/Aucune n'a été lancée/)).toBeTruthy();
    expect(page.getByText(/1 point reste à décider/)).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
    expect(create).not.toHaveBeenCalled();
    await press(user, "Créer le dépôt");
    await expect.poll(() => document.title).toBe("Déploiement de acme/demo-new sur local · Spillway");
    expect(create).toHaveBeenCalledWith({ environment: "local", owner: "acme", name: "demo-new", public: false, brief: true });
    expect(await client.briefs()).toEqual([]);
  });

  it("asks for an idea, or to pass", async () => {
    const { user } = await begin(linked(), true);
    expect(page.getByText(/gardé dans le dépôt, qui est public,/)).toBeTruthy();
    await press(user, "Continuer");
    const field = page.getByLabelText("Texte de départ");
    const why = await page.findByRole("alert");
    expect(document.activeElement).toBe(field);
    expect(field.getAttribute("aria-invalid")).toBe("true");
    expect(field.getAttribute("aria-describedby")?.split(" ")).toContain(why.id);
  });

  it("shows the prompt when it cannot be copied", async () => {
    const { user } = await begin();
    await fill(user, "Texte de départ", IDEA);
    await press(user, "Continuer");
    await title("Donnez ce prompt à un modèle");
    const refuse = vi.spyOn(navigator.clipboard, "writeText").mockRejectedValue(new Error("denied"));
    await press(user, "Copier le prompt et votre texte");
    expect(await page.findByRole("button", { name: "J'ai la réponse du modèle" })).toBeTruthy();
    refuse.mockRestore();
    expect(page.getByRole("region", { name: "Prompt et texte de départ" }).closest("details")!.open).toBe(true);
  });

  it("goes no further with a secret, and does not keep it", async () => {
    const { user, client } = await begin();
    await fill(user, "Texte de départ", `${IDEA}\nclé ${SECRET}`);
    // Said while typing, without a button.
    expect(await page.findByText(/La ligne 2 ressemble à un secret/)).toBeTruthy();
    await press(user, "Continuer");
    expect(document.activeElement).toBe(page.getByLabelText("Texte de départ"));
    expect(await axeViolations()).toEqual([]);
    await press(user, "Quitter et reprendre plus tard");
    expect(await page.findByText(/n'est pas gardé/)).toBeTruthy();
    expect((await client.openBrief(REPOSITORY)).idea).toBe("");
  });

  it("gives the message for the model when its answer is refused", async () => {
    const { user } = await begin();
    await toAnswer(user);
    await press(user, "Vérifier la réponse");
    expect((await page.findByRole("alert")).textContent).toContain("Collez d'abord");
    await fill(user, "Réponse du modèle", JSON.stringify({ ...DEFINITION, languages: 3, agents: { designer: {} } }));
    await press(user, "Vérifier la réponse");
    expect((await page.findByRole("alert")).textContent).toContain("2 points à corriger");
    expect(page.getByText(/Une liste de noms est attendue/)).toBeTruthy();
    expect(page.getByText(/Cet agent n'existe pas/)).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
    const fix = page.getByRole("button", { name: "Copier le message de correction" });
    await expect.poll(() => document.activeElement).toBe(fix);
    await user.click(fix);
    expect(await navigator.clipboard.readText()).toContain("- /languages:");
    // The mistakes stay while the next answer is pasted.
    await fill(user, "Nouvelle réponse du modèle", ANSWER);
    await new Promise((done) => setTimeout(done, 500));
    expect(page.getByText(/2 points à corriger/)).toBeTruthy();
    await press(user, "Vérifier la réponse");
    expect(await page.findByText(/Réponse valide/)).toBeTruthy();
    // Changed after the check: to be checked again.
    await user.type(page.getByLabelText("Réponse du modèle"), "x");
    expect(page.queryByText(/Réponse valide/)).toBeNull();
    expect(page.getByRole("button", { name: "Vérifier la réponse" })).toBeTruthy();
  });

  it("leaves no point without an answer or a later", async () => {
    const { user } = await begin();
    await toPoints(user);
    await press(user, "Continuer");
    const [up, asked] = page.getAllByLabelText<HTMLInputElement>("Votre réponse");
    await expect.poll(() => document.activeElement).toBe(up);
    expect(up!.getAttribute("aria-invalid")).toBe("true");
    const why = document.getElementById(up!.getAttribute("aria-describedby")!.split(" ")[0]!);
    expect(why?.textContent).toContain("Décider plus tard");
    await user.type(up!, "a && b");
    await user.type(asked!, "Oui");
    await press(user, "Continuer");
    expect(await page.findByText(/lancée sans shell/)).toBeTruthy();
    expect(document.activeElement).toBe(up);
    expect(await axeViolations()).toEqual([]);
    await press(user, "← Étape précédente");
    expect(document.activeElement).toBe(await title("Collez la réponse du modèle"));
  });

  it("is left, found again on the projects, then abandoned", async () => {
    const { user, client } = await begin();
    await toAnswer(user);
    await user.keyboard("{Escape}");
    expect(await page.findByText("La création de acme/demo-new est gardée sur ce poste.")).toBeTruthy();
    expect(await page.findByText("Création de acme/demo-new en pause")).toBeTruthy();
    expect(page.getByText(/Étape 3 sur 5 : réponse du modèle/)).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
    await user.click(page.getByRole("link", { name: "Reprendre la création de acme/demo-new" }));
    await title("Collez la réponse du modèle");
    await press(user, "← Étape précédente");
    await press(user, "← Étape précédente");
    expect((await page.findByLabelText<HTMLTextAreaElement>("Texte de départ")).value).toBe(IDEA);
    await press(user, "Quitter et reprendre plus tard");
    await press(user, "Abandonner la création de acme/demo-new");
    const question = await page.findByRole("alertdialog");
    expect(await client.briefs()).toHaveLength(1);
    await user.click(within(question).getByRole("button", { name: "Abandonner" }));
    await expect.poll(() => page.queryByText("Création de acme/demo-new en pause")).toBeNull();
    expect(await client.briefs()).toEqual([]);
  });

  it("shows a refusal of GitHub where it was asked", async () => {
    const { user, client } = await begin();
    client.createProject = () => Promise.reject(new CommandFailure("failed", "GitHub answered 500"));
    await toPoints(user);
    for (const box of page.getAllByRole("checkbox")) await user.click(box);
    await press(user, "Continuer");
    await press(user, "Créer le dépôt");
    expect((await page.findByRole("alert")).textContent).toContain("L'action a échoué");
    expect(location.hash).toBe(HASH);
    await title("Voici vos agents");
  });

  it("can be left when nothing can be kept", async () => {
    const { user, client } = await begin();
    client.saveBrief = () => Promise.reject(new CommandFailure("failed", "disk full"));
    await press(user, "Quitter et reprendre plus tard");
    expect(await page.findByRole("alert")).toBeTruthy();
    await press(user, "Quitter et reprendre plus tard");
    await expect.poll(() => location.hash).toBe("#/projects");
    expect(await page.findByText(/n'est pas gardé/)).toBeTruthy();
  });
});

describe("the definition of a project that exists", () => {
  const on = (tree: Record<string, unknown> | null) => linked({ definitions: { "acme/demo-api": { tree, pending: null } } });

  it("is completed by a pull request, from the page of the project", async () => {
    const user = userEvent.setup();
    const client = on(DEFINITION);
    mount(client, "#/projects/demo-api");
    expect(await page.findByText("2 points restent à décider")).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
    await user.click(page.getByRole("link", { name: "Compléter la définition" }));
    await title("Étape 1 sur 2 : Décidez ce qui reste ouvert");
    expect(page.queryByRole("button", { name: /Passer/ })).toBeNull();
    await user.type(page.getAllByLabelText("Votre réponse")[0]!, "pnpm dev");
    await user.click(page.getAllByRole("checkbox")[1]!);
    await press(user, "Continuer");
    await press(user, "Ouvrir la pull request");
    expect(await page.findByText("Pull request ouverte : relisez la définition sur GitHub.")).toBeTruthy();
    await expect.poll(() => location.hash).toBe("#/projects/demo-api");
    await page.findByRole("heading", { level: 1, name: "demo-api" });
    expect(page.queryByRole("link", { name: "Compléter la définition" })).toBeNull();
  });

  it("is written from the first step when there is none", async () => {
    const user = userEvent.setup();
    mount(on(null), "#/projects/demo-api");
    await user.click(await page.findByRole("link", { name: "Décrire le projet" }));
    await title("Étape 1 sur 5 : Décrivez votre projet");
    expect(page.queryByRole("button", { name: /Passer/ })).toBeNull();
    await press(user, "Quitter et reprendre plus tard");
    expect(await page.findByText("Vos réponses sont gardées sur ce poste.")).toBeTruthy();
    await expect.poll(() => location.hash).toBe("#/projects/demo-api");
  });

  it("is left alone when GitHub cannot tell, or when nothing is missing", async () => {
    for (const client of [fakeClient(), linked({ definitions: {} })]) {
      mount(client, "#/projects/demo-api");
      await page.findByRole("heading", { level: 1, name: "demo-api" });
      await new Promise((done) => setTimeout(done, 20));
      expect(page.queryByRole("link", { name: /définition|Décrire/ })).toBeNull();
      unmountAll();
    }
  });

  it("says why it cannot be opened, and lets go", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/brief/acme%2Fdemo-api");
    expect(await page.findByRole("alert")).toBeTruthy();
    await press(user, "Quitter et reprendre plus tard");
    await expect.poll(() => location.hash).toBe("#/projects");
    location.hash = "#/brief/nothing";
    expect(await page.findByText("Cette adresse ne désigne aucun dépôt.")).toBeTruthy();
  });
});
