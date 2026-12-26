import { expect, open, test } from "./fixtures";

test("the footer of a form dialog holds both buttons, and Enter still sends the form", async ({ page }) => {
  await open(page, "#/workspaces/new");
  const dialog = page.getByRole("dialog");
  await expect(dialog.locator(".dialog-actions button")).toHaveText(["Annuler", "Créer l'atelier"]);
  await dialog.getByLabel("Branche", { exact: true }).fill("feat/footer");
  await dialog.getByLabel("Branche", { exact: true }).press("Enter");
  await expect(dialog).toHaveCount(0);
});
