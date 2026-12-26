import { axeViolations, choose, expect, open, test } from "./fixtures";

test("a new task recalls the models of the chosen level", async ({ page }) => {
  await open(page, "#/tasks/new");
  await expect(page.getByRole("list", { name: /^Modèles du niveau 2/ }).getByRole("listitem")).toHaveCount(2);
  await choose(page, page.getByRole("combobox", { name: "Niveau" }), "5 · critique");
  await expect(page.getByText(/attend votre validation avant/)).toBeVisible();
  await expect(page.getByRole("list", { name: /^Modèles du niveau 5/ })).toContainText("provider-d/example-top@1");
  expect(await axeViolations(page)).toEqual([]);
});

test("a task at the highest level is lowered by keyboard only", async ({ page }) => {
  await open(page, "#/tasks/local%2Ft-4");
  await expect(page.getByRole("list", { name: /^Modèles du niveau 5/ })).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
  await page.getByRole("button", { name: "Passer au niveau 4" }).focus();
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("alertdialog");
  await expect(dialog.getByRole("button", { name: "Annuler" })).toBeFocused();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  await expect(page.getByText("Tâche passée au niveau 4.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Valider le niveau 5" })).toHaveCount(0);
});
