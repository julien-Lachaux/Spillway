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
  // The state signs of every screen: a disc with a bar, or with a "!".
  await expect(list.locator('.ruleset-icon[data-level="danger"]')).toHaveCount(2);
  await expect(list.locator('.ruleset-icon[data-level="warning"]')).toHaveCount(1);
  for (const [level, colour] of [["danger", "rgb(242, 81, 49)"], ["warning", "rgb(227, 160, 25)"]] as const) {
    const icon = list.locator(`.ruleset-icon[data-level="${level}"]`).first();
    await expect(icon).toHaveCSS("mask-image", new RegExp(`sign-${level}`));
    await expect(icon).toHaveCSS("background-color", colour);
    await expect(icon).toHaveCSS("width", "16px");
  }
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
  const rule = page.getByText("Version tags", { exact: true });
  // Its summary fits below it: scrolling to reach it would move the rule from under the pointer.
  await rule.evaluate((e) => e.scrollIntoView({ block: "center" }));
  await rule.hover();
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
    expect(await page.locator(".guided-scroll").evaluate((g) => g.scrollWidth - g.clientWidth)).toBeLessThanOrEqual(0);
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

test("the two reviews are chosen among the jobs with the keyboard", async ({ page }) => {
  await project(page, "demo-site");
  const section = page.getByRole("region", { name: "Revues exigées" });
  await section.getByRole("button", { name: "Choisir les jobs des deux revues" }).press("Enter");
  const dialog = page.getByRole("dialog", { name: "Choisir les deux revues" });
  const code = dialog.getByRole("combobox", { name: "Revue de la pull request" });
  const security = dialog.getByRole("combobox", { name: "Revue de sécurité" });
  await code.press("Enter");
  await expect(page.getByRole("option", { name: /nom variable/ })).toHaveAttribute("aria-disabled", "true");
  expect(await axeViolations(page)).toEqual([]);
  for (const width of WIDTHS) {
    await page.setViewportSize({ width, height: 800 });
    // A resize closes the list.
    expect(await dialog.evaluate((d) => d.scrollWidth - d.clientWidth)).toBeLessThanOrEqual(0);
  }
  await page.setViewportSize({ width: 1280, height: 800 });
  // The page can hear of the resize late: a letter typed in a list still open chooses nothing.
  await expect(code).toHaveAttribute("aria-expanded", "false");
  await code.press("C");
  await expect(code).toContainText("Code review");
  await security.press("S");
  await expect(security).toContainText("Security review");
  expect(await axeViolations(page)).toEqual([]);
  await dialog.getByRole("button", { name: "Ouvrir une pull request" }).press("Enter");
  await expect(page.getByText("Pull request #43 ouverte.")).toBeVisible();
  await expect(section.getByRole("heading", { name: "Revues exigées" })).toBeFocused();
  await expect(section.getByRole("link", { name: "Ouvrir la PR" })).toHaveAttribute("href", /\/pull\/43$/);
  expect(await axeViolations(page)).toEqual([]);
  for (const width of WIDTHS) {
    await page.setViewportSize({ width, height: 800 });
    const wide = await section.locator("*").evaluateAll((all) => all.filter((e) => e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).display !== "inline").length);
    expect(wide).toBe(0);
  }
});
