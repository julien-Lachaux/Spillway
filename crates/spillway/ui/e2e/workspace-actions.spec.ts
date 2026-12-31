import type { Page } from "@playwright/test";

import { axeViolations, expect, open, test, title, choose } from "./fixtures";

const dialog = (page: Page) => page.getByRole("alertdialog");
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });

/** The focused deletion button, held with a key, then confirmed by keyboard. */
async function holdAndConfirm(page: Page) {
  await page.keyboard.down("Enter");
  await expect(dialog(page)).toBeVisible();
  await page.keyboard.up("Enter");
  await confirm(page);
}

/** The question starts on the answer that changes nothing. */
async function confirm(page: Page) {
  await expect(dialog(page).getByRole("button", { name: "Annuler" })).toBeFocused();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
}

test("works the row menu by keyboard, and closes it with Escape", async ({ page }) => {
  await open(page, "#/environments/local");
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
  await expect(page.getByRole("link", { name: "docs/readme", exact: true })).toHaveCount(0);
  await expect(title(page)).toBeFocused();
});

test("says in the row why a workspace does not open, by keyboard", async ({ page }) => {
  await open(page, "#/environments/local");
  const opens = button(page, "Ouvrir demo-lib-docs-readme");
  const said = page.locator("td", { has: opens }).getByRole("status").first();
  await expect(said).toBeEmpty();
  await opens.focus();
  await page.keyboard.press("Enter");
  await expect(said).toBeVisible();
  await expect(said).toHaveText("Pas d'URL à ouvrir.");
  await expect(opens).toBeFocused();
});

test("removes a leftover route and puts the focus back", async ({ page }) => {
  await open(page, "#/environments/dev-server-1");
  const name = "Supprimer l'URL demo-old.dev.example.com";
  await button(page, name).focus();
  await holdAndConfirm(page);
  await expect(page.getByText("URL supprimée.")).toBeVisible();
  await expect(button(page, name)).toHaveCount(0);
  await expect(title(page)).toBeFocused();
});

test("chooses in a drop-down of a dialog, where Escape closes the list first", async ({ page }) => {
  await open(page, "#/tasks");
  await page.getByRole("link", { name: "Nouvelle tâche" }).click();
  const dialog = page.getByRole("dialog", { name: "Nouvelle tâche" });
  // Scoped to the dialog: the list behind it has a filter of the same name.
  const field = dialog.getByRole("combobox", { name: "Environnement" });
  await choose(page, field, "dev-server-1");
  await expect(dialog).toBeVisible();
  await expect(field).toContainText("dev-server-1");
  await field.press("Enter");
  await expect(page.getByRole("listbox")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("listbox")).toHaveCount(0);
  await expect(dialog).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(title(page)).toHaveText("Tâches");
});

test("removes an environment and goes back to the list", async ({ page }) => {
  await open(page, "#/environments/dev-server-2");
  await button(page, "Retirer l'environnement").focus();
  await page.keyboard.down("Enter");
  await expect(dialog(page)).toBeVisible();
  await page.keyboard.up("Enter");
  await expect(dialog(page)).toContainText("1 atelier");
  await dialog(page).getByRole("textbox").fill("dev-server-2");
  await dialog(page).getByRole("button", { name: "Retirer l'environnement" }).press("Enter");
  await expect(page.getByText("Environnement dev-server-2 retiré.")).toBeVisible();
  await expect(title(page)).toHaveText("Environnements");
  await expect(page.getByRole("link", { name: "dev-server-2", exact: true })).toHaveCount(0);
});

test("removes the merged workspaces of a project after a question that lists them, by keyboard", async ({ page }) => {
  await open(page, "#/projects/demo-site");
  const remove = button(page, "Supprimer les ateliers fusionnés");
  await remove.focus();
  await page.keyboard.press("Enter");
  await expect(dialog(page).getByRole("listitem")).toHaveText(["feat/export sur dev-server-1, pull request n° 12"]);
  expect(await axeViolations(page)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("link", { name: "feat/export", exact: true })).toBeVisible();

  await remove.focus();
  await page.keyboard.press("Enter");
  await confirm(page);
  await expect(page.getByText("1 atelier supprimé.")).toBeVisible();
  await expect(page.getByRole("link", { name: "feat/export", exact: true })).toHaveCount(0);
  await expect(page.getByRole("link", { name: "fix/login", exact: true })).toBeVisible();
  await expect(remove).toHaveCount(0);
  await expect(title(page)).toBeFocused();
});
