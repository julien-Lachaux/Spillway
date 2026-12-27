import { axeViolations, expect, open, test, title } from "./fixtures";

test("a repository is trusted from its environment, with the keyboard", async ({ page }) => {
  await open(page, "#/environments/dev-server-1");
  const section = page.getByRole("region", { name: "Dépôts fiables", exact: true });
  const row = section.getByRole("row", { name: /demo-api/ });
  await expect(row).toContainText("Aucun agent ne démarre ici");
  expect(await axeViolations(page)).toEqual([]);

  const button = row.getByRole("button", { name: /^Déclarer fiable/ });
  await button.focus();
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog");
  await expect(dialog).toContainText("sans isolation");
  const box = dialog.getByRole("checkbox", { name: /J'ai relu ce dépôt/ });
  await expect(box).toBeFocused();
  expect(await axeViolations(page)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(button).toBeFocused();

  await page.keyboard.press("Enter");
  await page.keyboard.press("Space");
  await expect(box).toBeChecked();
  await dialog.getByLabel("Phrase secrète de la clé opérateur").fill("made up");
  await page.keyboard.press("Enter");
  await expect(page.getByText("github.com/acme/demo-api est fiable sur dev-server-1.")).toBeVisible();
  await expect(row.getByText("Fiable", { exact: true })).toBeVisible();
  await expect(row.getByRole("button", { name: /^Retirer la confiance/ })).toBeFocused();
  expect(await page.content()).not.toContain("made up");
});

test("the project of a repository that no agent can start in is one link away", async ({ page }) => {
  await open(page, "#/environments/dev-server-1");
  await page.getByRole("link", { name: "Changer le mode des agents de demo-api" }).click();
  await expect(title(page)).toHaveText("demo-api");
});
