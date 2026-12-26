import { expect, open, test } from "./fixtures";

test("the actions of a workspace are in sight in a narrow window, and stay so with the keyboard", async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 });
  await open(page, "#/workspaces");
  const table = page.locator(".scroll.workspaces");
  const button = table.getByRole("button", { name: /^Ouvrir / }).first();
  await expect(button).toBeInViewport({ ratio: 1 });
  await button.focus();
  expect(await table.evaluate((frame) => frame.scrollLeft)).toBe(0);
});

test("the footer of a form dialog holds both buttons, and Enter still sends the form", async ({ page }) => {
  await open(page, "#/workspaces/new");
  const dialog = page.getByRole("dialog");
  await expect(dialog.locator(".dialog-actions button")).toHaveText(["Annuler", "Créer l'atelier"]);
  await dialog.getByLabel("Branche", { exact: true }).fill("feat/footer");
  await dialog.getByLabel("Branche", { exact: true }).press("Enter");
  await expect(dialog).toHaveCount(0);
});
