import type { Page } from "@playwright/test";

import { axeViolations, expect, linkGithub, test, title } from "./fixtures";

async function project(page: Page, name: string): Promise<void> {
  await linkGithub(page);
  await page.getByRole("link", { name: "Projets", exact: true }).first().press("Enter");
  await page.getByRole("link", { name, exact: true }).press("Enter");
  await expect(title(page)).toHaveText(name);
}

const WIDTHS = [1280, 800, 620];

test("the rules of GitHub are read, compared and corrected with the keyboard", async ({ page }) => {
  await project(page, "demo-site");
  const list = page.getByRole("list", { name: "Règles à corriger" });
  await expect(list.getByRole("button")).toHaveCount(3);
  expect(await axeViolations(page)).toEqual([]);
  // No text leaves its row, however narrow the window.
  for (const width of WIDTHS) {
    await page.setViewportSize({ width, height: 800 });
    const wide = await page.locator(".rulesets, .ruleset, .ruleset > *").evaluateAll((all) =>
      all.filter((e) => !e.classList.contains("visually-hidden") && e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).display !== "inline").length,
    );
    expect(wide).toBe(0);
  }
  await page.setViewportSize({ width: 1280, height: 800 });

  const more = page.getByRole("button", { name: "Voir le détail de la règle Required reviews" });
  await page.keyboard.press("Tab");
  await more.focus();
  const tip = page.locator(".ruleset-tip");
  await expect(tip).toContainText("manque spillway/review-security");
  expect(await axeViolations(page)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(tip).toHaveCount(0);

  await more.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Required reviews" });
  await expect(dialog).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
  await dialog.getByRole("button", { name: "Ouvrir la règle sur GitHub" }).press("Enter");
  await dialog.getByRole("button", { name: "Vérifier à nouveau" }).press("Enter");
  await expect(dialog.getByText("Règle conforme.")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByText("Voir les autres règles (3)")).toBeFocused();
});

test("the summary of a rule stays while the pointer is on it", async ({ page }) => {
  await project(page, "demo-site");
  await page.getByText("Version tags", { exact: true }).hover();
  const tip = page.locator(".ruleset-tip");
  await expect(tip).toContainText("elle ne protège rien");
  await tip.hover();
  await expect(tip).toBeVisible();
  await title(page).hover();
  await expect(tip).toHaveCount(0);
});

test("the settings of the repository are finished with the keyboard", async ({ page }) => {
  await project(page, "demo-site");
  await page.getByRole("button", { name: "Terminer les réglages" }).press("Enter");
  await expect(page.getByRole("heading", { name: /Mettez les règles en place/ })).toBeFocused();
  expect(await axeViolations(page)).toEqual([]);
  for (const width of WIDTHS) {
    await page.setViewportSize({ width, height: 800 });
    expect(await page.getByRole("dialog").evaluate((g) => g.scrollWidth - g.clientWidth)).toBeLessThanOrEqual(0);
  }
  await page.getByRole("button", { name: /^Enregistrer le fichier et ouvrir GitHub/ }).press("Enter");
  await page.getByRole("button", { name: "Continuer" }).press("Enter", { timeout: 15_000 });
  await expect(page.getByRole("heading", { name: /Choisissez la branche par défaut/ })).toBeFocused();
  await page.getByRole("button", { name: /^Ouvrir les réglages du dépôt/ }).press("Enter");
  await page.getByRole("button", { name: "Continuer" }).press("Enter", { timeout: 15_000 });
  await expect(page.getByRole("heading", { name: "Le dépôt est réglé" })).toBeFocused();
  await page.getByRole("button", { name: "Terminer" }).press("Enter");
  await expect(page.getByRole("region", { name: "Réglages du dépôt sur GitHub" })).toHaveCount(0);
  await expect(page.getByText("Toutes les règles attendues sont conformes.")).toHaveCount(0);
  await expect(page.getByText("4 conformes")).toBeVisible();
});

test("a project leaves its group with the keyboard", async ({ page }) => {
  await project(page, "tools/demo-cli");
  await page.getByRole("button", { name: "Changer de groupe" }).press("Enter");
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("combobox").press("Home");
  expect(await axeViolations(page)).toEqual([]);
  await dialog.getByRole("button", { name: "Appliquer" }).press("Enter");
  await expect(title(page)).toHaveText("demo-cli");
  await expect(title(page)).toBeFocused();
});
