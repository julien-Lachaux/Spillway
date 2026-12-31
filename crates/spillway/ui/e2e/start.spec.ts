import type { Page } from "@playwright/test";

import { axeViolations, expect, open, test } from "./fixtures";

const steps = (page: Page, name: string) => page.getByRole("list", { name }).locator(".state");

test("shows where a start failed, then follows the three steps of the next one to its end", async ({ page }) => {
  await open(page, "#/workspaces/dev-server-1%2Fdemo-site-feat-export");
  await expect(steps(page, "Étapes du démarrage")).toHaveText(["Terminé", "Échec", "En attente"]);
  expect(await axeViolations(page)).toEqual([]);

  // The fake takes its time after a failure.
  const again = page.getByRole("button", { name: "Relancer le démarrage de demo-site-feat-export" });
  await again.press("Enter");
  await expect(steps(page, "Démarrage en cours")).toHaveText(["En cours…", "En attente", "En attente"]);
  await expect(again).toBeFocused();
  expect(await axeViolations(page)).toEqual([]);

  await expect(page.getByText("Démarrage : Démarrage des conteneurs, étape 2 sur 3.")).toBeAttached();
  await expect(steps(page, "Démarrage en cours")).toHaveText(["Terminé", "En cours…", "En attente"]);

  await expect(page.getByText("Atelier démarré.")).toBeAttached();
  await expect(page.getByRole("list", { name: "Démarrage en cours" })).toHaveCount(0);
  await expect(page.getByText("Atelier demo-site-feat-export démarré.")).toBeVisible();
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
