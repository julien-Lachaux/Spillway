import type { Page } from "@playwright/test";

import { axeViolations, expect, open, test } from "./fixtures";

/** Set to write a screenshot of every step there. */
const shots = process.env.E2E_SHOTS;

const ANSWER = JSON.stringify({
  schema_version: 1,
  project: { name: "demo-new", surfaces: ["ui", "service"] },
  languages: "to-be-decided",
  workspace: { up: "to-be-decided" },
  tests: { unit: { command: ["pnpm", "test"] } },
  open_questions: [{ question: "Les notes doivent-elles rester lisibles hors connexion ?" }],
});

async function link(page: Page): Promise<void> {
  await open(page, "#/link-github");
  await page.getByRole("button", { name: "Lier un compte" }).press("Enter");
  await expect(page.getByText("Compte lié : octo-example")).toBeVisible();
}
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const step = (page: Page, name: string) => page.getByRole("heading", { level: 1, name: new RegExp(name) });

/** Nothing leaves the window, however narrow it is, and axe finds nothing. */
async function holds(page: Page, name: string): Promise<void> {
  for (const width of [1280, 640]) {
    await page.setViewportSize({ width, height: 800 });
    const guide = page.getByRole("dialog");
    expect(await guide.evaluate((g) => g.scrollWidth - g.clientWidth)).toBeLessThanOrEqual(0);
    if (shots) await page.screenshot({ path: `${shots}/brief-${name}-${width}.png` });
  }
  await page.setViewportSize({ width: 1280, height: 800 });
  expect(await axeViolations(page)).toEqual([]);
}

test("a project is described with the keyboard, left, resumed, then created", async ({ page }) => {
  await link(page);
  await page.getByRole("link", { name: "Ajouter un projet" }).press("Enter");
  await page.getByLabel("Nom du projet").fill("demo-new");
  await page.getByLabel("Nom du projet").press("Enter");
  await button(page, "Continuer").press("Enter");
  await button(page, "Décrire le projet").press("Enter");

  await expect(step(page, "Décrivez votre projet")).toBeFocused();
  await page.getByLabel("Texte de départ").fill(`Une application de notes.\npassword=hunter2`);
  await expect(page.getByText(/La ligne 2 ressemble à un secret/)).toBeVisible();
  await holds(page, "idea");
  await page.getByLabel("Texte de départ").fill("Une application de notes.");
  await button(page, "Continuer").press("Enter");

  await expect(step(page, "Donnez ce prompt à un modèle")).toBeFocused();
  await button(page, "Copier le prompt et votre texte").press("Enter");
  await expect(button(page, "J'ai la réponse du modèle")).toBeFocused();
  const text = page.getByRole("region", { name: "Prompt et texte de départ" });
  if (!(await text.isVisible())) await page.getByText("Voir ce qui est copié").press("Enter");
  await expect(text).toBeVisible();
  await holds(page, "prompt");
  await button(page, "J'ai la réponse du modèle").press("Enter");

  await page.getByLabel("Réponse du modèle").fill(ANSWER.replace('"to-be-decided"', "3"));
  await button(page, "Vérifier la réponse").press("Enter");
  await expect(button(page, "Copier le message de correction")).toBeFocused();
  await holds(page, "refused");
  await page.getByLabel("Nouvelle réponse du modèle").fill(ANSWER);
  await button(page, "Vérifier la réponse").press("Enter");
  await expect(page.getByText(/Réponse valide/)).toBeVisible();
  await expect(button(page, "Continuer")).toBeFocused();
  await holds(page, "answer");

  // Left on the way: found again on the projects, where it was.
  await page.keyboard.press("Escape");
  await expect(page.getByText("Création de octo-example/demo-new en pause")).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
  if (shots) await page.screenshot({ path: `${shots}/brief-paused.png` });
  await page.getByRole("link", { name: "Reprendre la création de octo-example/demo-new" }).press("Enter");
  await button(page, "Continuer").press("Enter");

  await expect(step(page, "Décidez ce qui reste ouvert")).toBeFocused();
  await button(page, "Continuer").press("Enter");
  const answers = page.getByLabel("Votre réponse");
  await expect(answers.first()).toBeFocused();
  await holds(page, "points");
  await answers.nth(0).fill("TypeScript");
  await answers.nth(1).fill("pnpm dev");
  await page.getByRole("checkbox", { name: "Décider plus tard" }).nth(2).press("Space");
  await button(page, "Continuer").press("Enter");

  await expect(step(page, "Voici vos agents")).toBeFocused();
  await expect(page.getByText(/1 point reste à décider/)).toBeVisible();
  await holds(page, "agents");
  await button(page, "Créer le dépôt").press("Enter");
  await expect(page.getByRole("heading", { name: /Ajoutez la clé de déploiement/ })).toBeFocused();
});

test("the definition of a project is completed by a pull request", async ({ page }) => {
  await link(page);
  await page.getByRole("link", { name: "Projets", exact: true }).first().press("Enter");
  await page.getByRole("link", { name: "demo-api", exact: true }).first().press("Enter");
  await expect(page.getByText("2 points restent à décider")).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
  if (shots) await page.screenshot({ path: `${shots}/brief-project.png` });
  await page.getByRole("link", { name: "Compléter la définition" }).press("Enter");
  await expect(step(page, "Décidez ce qui reste ouvert")).toBeFocused();
  await page.getByLabel("Votre réponse").first().fill("pnpm test:e2e");
  await page.getByRole("checkbox", { name: "Décider plus tard" }).nth(1).press("Space");
  await button(page, "Continuer").press("Enter");
  await button(page, "Ouvrir la pull request").press("Enter");
  await expect(page.getByText(/Pull request ouverte/)).toBeVisible();
  await expect(page.getByRole("heading", { level: 1, name: "demo-api" })).toBeVisible();
  await expect(page.getByRole("link", { name: "Compléter la définition" })).toHaveCount(0);
});
