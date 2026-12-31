import type { Page } from "@playwright/test";

import { axeViolations, expect, linkGithub, test, title } from "./fixtures";

async function project(page: Page): Promise<void> {
  await linkGithub(page);
  await page.getByRole("link", { name: "Projets", exact: true }).first().press("Enter");
  await page.getByRole("link", { name: "demo-api", exact: true }).press("Enter");
  await expect(title(page)).toHaveText("demo-api");
}
const widths = [1280, 800, 620];

test("agents are turned off by a pull request, with the keyboard", async ({ page }) => {
  await project(page);
  const choose = page.getByRole("button", { name: "Choisir les agents actifs" });
  await expect(choose).not.toHaveAttribute("aria-disabled", "true");
  await choose.press("Enter");
  const dialog = page.getByRole("dialog");
  const submit = dialog.getByRole("button", { name: "Ouvrir la pull request" });
  await expect(submit).toHaveAccessibleDescription(/Aucun changement/);
  await page.keyboard.press("Escape");
  await expect(choose).toBeFocused();

  await choose.press("Enter");
  for (const name of ["Relecteur de code", "Relecteur sécurité"]) {
    const box = dialog.getByRole("checkbox", { name });
    await expect(box).toBeChecked();
    await box.press("Space");
    await expect(box).not.toBeChecked();
  }
  await expect(dialog.getByText("Aucun agent ne relira plus", { exact: false }).first()).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
  for (const width of widths) {
    await page.setViewportSize({ width, height: 800 });
    expect(await dialog.evaluate((g) => g.scrollWidth - g.clientWidth)).toBeLessThanOrEqual(0);
    await expect(submit).toBeInViewport({ ratio: 1 });
  }
  await submit.press("Enter");
  await expect(dialog).toHaveCount(0);
  await expect(choose).toBeFocused();
  await expect(choose).toHaveAttribute("aria-disabled", "true");
  await expect(choose).toHaveAccessibleDescription(/attend sa revue/);
  expect(await axeViolations(page)).toEqual([]);
});

test("an agent receives the instructions of the project, with the keyboard", async ({ page }) => {
  await project(page);
  const customise = page.getByRole("button", { name: "Personnaliser : Correcteur" });
  await expect(customise).not.toHaveAttribute("aria-disabled", "true");
  await customise.press("Enter");
  const dialog = page.getByRole("dialog");
  const field = dialog.getByRole("textbox", { name: "Consignes du projet" });
  await expect(field).toBeFocused();
  // Spillway's text is read, and scrolled, with the keyboard.
  const given = dialog.getByRole("region", { name: "Texte de Spillway (non modifiable)" });
  await given.focus();
  await expect(given).toBeFocused();
  await field.fill("- Never change the public API.");
  expect(await axeViolations(page)).toEqual([]);
  const submit = dialog.getByRole("button", { name: "Ouvrir la pull request" });
  for (const width of widths) {
    await page.setViewportSize({ width, height: 800 });
    expect(await dialog.evaluate((g) => g.scrollWidth - g.clientWidth)).toBeLessThanOrEqual(0);
    await expect(submit).toBeInViewport({ ratio: 1 });
  }
  await submit.press("Enter");
  await expect(dialog).toHaveCount(0);
  await expect(customise).toBeFocused();
  await expect(customise).toHaveAccessibleDescription(/En attente de revue/);
  expect(await axeViolations(page)).toEqual([]);
});
