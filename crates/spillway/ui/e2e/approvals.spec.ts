import { axeViolations, expect, open, test, title } from "./fixtures";

test("commands are read, then approved with the keyboard and one passphrase", async ({ page }) => {
  await open(page, "#/overview");
  await page.getByRole("link", { name: /Relire et approuver/ }).first().click();
  await expect(title(page)).toHaveText("Commandes à approuver");
  await expect(title(page)).toBeFocused();
  await expect(page.getByRole("region", { name: /Ce qui a changé dans .spillway/ })).toContainText("rm -rf");

  const button = page.getByRole("button", { name: "Approuver les 2 commandes…" });
  await button.focus();
  await page.keyboard.press("Enter");
  const field = page.getByLabel("Phrase secrète de la clé opérateur");
  await expect(field).toBeFocused();
  expect(await axeViolations(page)).toEqual([]);
  // A refusal keeps the dialog, empties the field and keeps the focus there.
  await field.fill("wrong");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("alert")).toContainText("n'ouvre pas la clé opérateur");
  await expect(field).toHaveValue("");
  await expect(field).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  await page.getByRole("button", { name: "Approuver les 2 commandes…" }).click();
  await field.fill("made up");
  await page.keyboard.press("Enter");
  await expect(page.getByText("2 commandes approuvées.")).toBeVisible();
  await expect(page.getByText("Rien à approuver")).toBeVisible();
  await expect(title(page)).toBeFocused();
  // Nothing of it is left in the page.
  expect(await page.content()).not.toContain("made up");
});

test("a workspace whose script waits can still be removed, with a warning", async ({ page }) => {
  await open(page, "#/workspaces/dev-server-1%2Fdemo-site-feat-search");
  await expect(page.getByText("Commande à approuver : workspace.down")).toBeVisible();
  const remove = page.getByRole("button", { name: "Supprimer l'atelier" });
  await remove.click({ delay: 800 });
  const dialog = page.getByRole("alertdialog");
  await expect(dialog).toContainText("Le script de nettoyage ne sera pas lancé");
  expect(await axeViolations(page)).toEqual([]);
  await dialog.getByRole("link", { name: "Relire et approuver d'abord" }).click();
  await expect(title(page)).toHaveText("Commandes à approuver");
  await expect(dialog).toHaveCount(0);
});
