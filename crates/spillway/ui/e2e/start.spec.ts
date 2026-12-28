import type { Page } from "@playwright/test";

import { axeViolations, expect, open, test, title } from "./fixtures";

const steps = (page: Page, name: string) => page.getByRole("list", { name }).locator(".state");

/** By keyboard, from the list to the form. The fake takes its time on a `*slow*` branch. */
async function create(page: Page, branch: string) {
  await open(page, "#/workspaces");
  await page.getByRole("link", { name: "Nouvel atelier" }).press("Enter");
  await page.getByRole("textbox", { name: "Branche", exact: true }).fill(branch);
  await page.getByRole("textbox", { name: "Branche", exact: true }).press("Enter");
}

test("follows the three steps of a start to its end", async ({ page }) => {
  await create(page, "feat/slow");
  await expect(title(page)).toHaveText("feat/slow");
  await expect(title(page)).toBeFocused();
  await expect(steps(page, "Démarrage en cours")).toHaveText(["En cours…", "En attente", "En attente"]);
  expect(await axeViolations(page)).toEqual([]);

  await expect(page.getByText("Démarrage : Démarrage des conteneurs, étape 2 sur 3.")).toBeAttached();
  await expect(steps(page, "Démarrage en cours")).toHaveText(["Terminé", "En cours…", "En attente"]);
  await expect(title(page)).toBeFocused();

  await expect(page.getByText("Atelier démarré.")).toBeAttached();
  await expect(page.getByRole("list", { name: "Démarrage en cours" })).toHaveCount(0);
  await expect(page.getByText("Atelier créé.")).toBeVisible();
});

test("shows where a start failed", async ({ page }) => {
  await create(page, "feat/broken");
  await expect(title(page)).toHaveText("feat/broken");
  await expect(steps(page, "Étapes du démarrage")).toHaveText(["Terminé", "Échec", "En attente"]);
  await expect(page.getByText("Le démarrage a échoué à l'étape : Démarrage des conteneurs.")).toBeAttached();
  await expect(page.getByRole("button", { name: "Relancer le démarrage de demo-site-feat-broken" })).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
});

test("says that a workspace has launched no run", async ({ page }) => {
  await open(page, "#/workspaces/local%2Fdemo-lib-docs-readme");
  await expect(page.getByRole("heading", { name: "Runs", exact: true })).toBeVisible();
  await expect(page.getByText("Aucun run lancé depuis cet atelier.")).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
});

test("a running workspace starts again with the keyboard", async ({ page }) => {
  await open(page, "#/workspaces/local%2Fdemo-site-fix-login");
  const again = page.getByRole("button", { name: "Redémarrer demo-site-fix-login" });
  await again.focus();
  await page.keyboard.press("Enter");
  await expect(page.getByText("Atelier demo-site-fix-login démarré.")).toBeVisible();
  await expect(again).toBeFocused();
});
