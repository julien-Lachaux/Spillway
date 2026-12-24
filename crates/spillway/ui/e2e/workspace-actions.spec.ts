import type { Page } from "@playwright/test";

import { axeViolations, expect, open, test, title } from "./fixtures";

const dialog = (page: Page) => page.getByRole("alertdialog");
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });

/** The focused deletion button, held with a key, then confirmed by keyboard. */
async function holdAndConfirm(page: Page) {
  await page.keyboard.down("Enter");
  await expect(dialog(page)).toBeVisible();
  await page.keyboard.up("Enter");
  await expect(dialog(page).getByRole("button", { name: "Annuler" })).toBeFocused();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
}

test("works the row menu by keyboard, and closes it with Escape", async ({ page }) => {
  await open(page, "#/workspaces");
  const summary = page.getByLabel("Autres actions sur demo-lib-docs-readme");
  await summary.focus();
  await page.keyboard.press("Enter");
  const remove = button(page, "Supprimer demo-lib-docs-readme");
  await expect(remove).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
  await page.keyboard.press("Tab");
  await page.keyboard.press("Escape");
  await expect(remove).toBeHidden();
  await expect(summary).toBeFocused();

  await page.keyboard.press("Enter");
  await remove.focus();
  await holdAndConfirm(page);
  await expect(page.getByText("Atelier demo-lib-docs-readme supprimé.")).toBeVisible();
  await expect(page.getByRole("rowheader", { name: "demo-lib-docs-readme" })).toHaveCount(0);
  await expect(title(page)).toBeFocused();
});

test("removes a leftover route and puts the focus back", async ({ page }) => {
  await open(page, "#/workspaces");
  const name = "Supprimer l'URL demo-old.dev.example.com";
  await button(page, name).focus();
  await holdAndConfirm(page);
  await expect(page.getByText("URL supprimée.")).toBeVisible();
  await expect(button(page, name)).toHaveCount(0);
  await expect(title(page)).toBeFocused();
});

test("creates a workspace", async ({ page }) => {
  await open(page, "#/workspaces");
  await page.getByRole("link", { name: "Nouvel atelier" }).click();
  await page.getByRole("textbox", { name: "Branche", exact: true }).fill("feat/new");
  await button(page, "Créer l'atelier").click();
  await expect(title(page)).toHaveText("demo-site-feat-new");
});

test("removes an environment and goes back to the list", async ({ page }) => {
  await open(page, "#/environments/dev-server-2");
  await button(page, "Retirer l'environnement").focus();
  await holdAndConfirm(page);
  await expect(page.getByText("Environnement dev-server-2 retiré.")).toBeVisible();
  await expect(title(page)).toHaveText("Environnements");
  await expect(page.getByRole("link", { name: "dev-server-2", exact: true })).toHaveCount(0);
});
