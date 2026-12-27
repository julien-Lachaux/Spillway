import type { Page } from "@playwright/test";

import { axeViolations, expect, linkGithub, test, title } from "./fixtures";

async function project(page: Page, name: string): Promise<void> {
  await linkGithub(page);
  await page.getByRole("link", { name: "Projets", exact: true }).first().press("Enter");
  await page.getByRole("link", { name, exact: true }).press("Enter");
  await expect(title(page)).toHaveText(name);
}

test("the mode of the agents is changed by a pull request, with the keyboard", async ({ page }) => {
  await project(page, "demo-api");
  const change = page.locator(".summary").getByRole("button", { name: "Changer le mode des agents" });
  await expect(change).toHaveAttribute("aria-disabled", "false");
  await change.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Mode des agents de demo-api" });
  await expect(dialog).toBeVisible();
  const submit = dialog.getByRole("button", { name: "Ouvrir la pull request" });
  await expect(submit).toHaveAccessibleDescription("C'est le mode actuel : choisissez-en un autre.");
  expect(await axeViolations(page)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(change).toBeFocused();

  await change.press("Enter");
  // The arrows go through the radios, as anywhere.
  await dialog.locator("input[type=radio]:checked").focus();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await expect(dialog.getByRole("radio", { name: /Conteneur/ })).toBeChecked();
  const image = dialog.getByRole("textbox", { name: "Image des agents" });
  await image.fill(`registry.example.com/agent:1@sha256:${"ab".repeat(32)}`);
  expect(await axeViolations(page)).toEqual([]);
  for (const width of [1280, 800, 620]) {
    await page.setViewportSize({ width, height: 800 });
    expect(await dialog.evaluate((g) => g.scrollWidth - g.clientWidth)).toBeLessThanOrEqual(0);
  }
  await page.setViewportSize({ width: 1280, height: 800 });
  await image.press("Enter");

  await expect(dialog).toHaveCount(0);
  await expect(change).toBeFocused();
  await expect(change).toHaveAttribute("aria-disabled", "true");
  await expect(change).toHaveAccessibleDescription(/Un changement attend sa revue/);
  await expect(page.getByRole("button", { name: /^Ouvrir la pull request sur GitHub/ })).toBeVisible();
  await change.press("Enter");
  await expect(dialog).toHaveCount(0);
  expect(await axeViolations(page)).toEqual([]);
  for (const width of [800, 620]) {
    await page.setViewportSize({ width, height: 800 });
    expect(await page.locator(".summary").evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThanOrEqual(0);
  }
});

test("the passphrase of the key is asked when the pull request needs it, with the keyboard", async ({ page }) => {
  await project(page, "demo-lib");
  const change = page.locator(".summary").getByRole("button", { name: "Changer le mode des agents" });
  await expect(change).toHaveAttribute("aria-disabled", "false");
  await change.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Mode des agents de demo-lib" });
  await dialog.locator("input[type=radio]:checked").focus();
  await page.keyboard.press("ArrowDown");
  await dialog.getByRole("button", { name: "Ouvrir la pull request" }).press("Enter");
  const open = dialog.getByRole("button", { name: "Saisir la phrase secrète" });
  await expect(open).toBeFocused();
  expect(await axeViolations(page)).toEqual([]);
  await open.press("Enter");
  const asked = page.getByRole("dialog", { name: "Ouvrir la clé SSH de ce poste" });
  await expect(asked.getByLabel("Phrase secrète de la clé")).toBeFocused();
  expect(await axeViolations(page)).toEqual([]);
  // Escape leaves the question only.
  await page.keyboard.press("Escape");
  await expect(asked).toHaveCount(0);
  await expect(open).toBeFocused();
  await open.press("Enter");
  await page.keyboard.type("correct horse battery");
  await page.keyboard.press("Enter");
  await expect(dialog).toHaveCount(0);
  await expect(page.getByRole("button", { name: /^Ouvrir la pull request sur GitHub/ })).toBeVisible();
});
