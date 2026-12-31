import { expect, open, test } from "./fixtures";

test("the actions of a workspace are in sight in a narrow window, and stay so with the keyboard", async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 });
  await open(page, "#/projects/demo-site");
  const table = page.locator(".scroll.workspaces");
  const button = table.getByRole("button", { name: /^Ouvrir / }).first();
  await page.getByRole("heading", { name: "Ateliers", exact: true }).evaluate((one) => one.scrollIntoView());
  await expect(button).toBeInViewport({ ratio: 1 });
  await button.focus();
  expect(await table.evaluate((frame) => frame.scrollLeft)).toBe(0);
});

test("the footer of a form dialog holds both buttons, and Enter still sends the form", async ({ page }) => {
  await open(page, "#/tasks/new");
  const dialog = page.getByRole("dialog");
  await expect(dialog.locator(".dialog-actions button")).toHaveText(["Annuler", "Créer la tâche"]);
  await dialog.getByLabel("Consignes", { exact: true }).fill("Say it");
  await dialog.getByLabel("Titre", { exact: true }).fill("Footer");
  await dialog.getByLabel("Titre", { exact: true }).press("Enter");
  await expect(dialog).toHaveCount(0);
});
