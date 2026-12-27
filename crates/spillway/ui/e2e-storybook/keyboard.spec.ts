import { expect, test, type Page } from "@playwright/test";

// The guided screens, walked from their stories with the keyboard alone.

async function start(page: Page, id: string): Promise<void> {
  await page.goto(`/iframe.html?id=${id}&viewMode=story&globals=a11y.manual:!true`);
  await expect(page.getByRole("heading", { level: 1 }).filter({ visible: true }).first()).toBeVisible();
}

/** Goes to a button or a field with Tab, as many times as it takes, and no more than once around. */
async function reach(page: Page, role: "button" | "textbox", name: string | RegExp): Promise<void> {
  const wanted = page.getByRole(role, { name }).first();
  await expect(wanted).toBeVisible({ timeout: 15_000 });
  await expect(wanted).not.toHaveAttribute("aria-disabled", "true", { timeout: 15_000 });
  for (let i = 0; i < 60; i++) {
    if (await wanted.evaluate((element) => element === document.activeElement)) return;
    await page.keyboard.press("Tab");
  }
  throw new Error(`${name} is not reached with Tab`);
}
async function press(page: Page, ...names: (string | RegExp)[]): Promise<void> {
  for (const name of names) {
    await reach(page, "button", name);
    await page.keyboard.press("Enter");
  }
}
const step = (page: Page, name: string | RegExp) => page.getByRole("heading", { level: 1, name });

test("the first launch goes through its three steps", async ({ page }) => {
  await start(page, "screens-welcome--first");
  await expect(step(page, "Bienvenue dans Spillway")).toBeVisible();
  await press(page, "Continuer");
  await expect(page.locator('[aria-current="step"]')).toContainText("GitHub");
  await press(page, "Passer cette étape");
  await expect(page.locator('[aria-current="step"]')).toContainText("Projet");
});

test("the account is linked", async ({ page }) => {
  await start(page, "screens-github--code");
  await expect(step(page, /Liez votre compte/)).toBeFocused();
  await press(page, "Copier le code et ouvrir GitHub", "Continuer");
  await expect(step(page, /Choisissez les dépôts/)).toBeFocused();
  await press(page, "Continuer");
  await expect(step(page, "GitHub est prêt")).toBeFocused();
});

test("the settings of the repository are finished", async ({ page }) => {
  await start(page, "screens-projects--settings");
  await expect(step(page, /Mettez les règles en place/)).toBeFocused();
  await press(page, /^Enregistrer le fichier et ouvrir GitHub/, "Continuer");
  await expect(step(page, /Choisissez la branche par défaut/)).toBeFocused();
  await press(page, /^Ouvrir les réglages du dépôt/, "Continuer");
  await expect(step(page, "Le dépôt est réglé")).toBeFocused();
});

test("a project is described, then left for later", async ({ page }) => {
  await start(page, "screens-new-project--checks");
  await press(page, "Décrire le projet");
  await expect(step(page, /Décrivez votre projet/)).toBeFocused();
  await reach(page, "textbox", "Texte de départ");
  await page.keyboard.type("Une application de notes.");
  // Tab leaves the text: it is not a trap.
  await press(page, "Continuer");
  await expect(step(page, /Donnez ce prompt à un modèle/)).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(page.getByText("Création de octo-example/demo-new en pause")).toBeVisible();
});
