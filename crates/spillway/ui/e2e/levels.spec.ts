import { axeViolations, choose, expect, open, test } from "./fixtures";

test("a new task recalls the models of the chosen level", async ({ page }) => {
  await open(page, "#/tasks/new");
  await expect(page.getByRole("list", { name: /^Modèles du niveau 2/ }).getByRole("listitem")).toHaveCount(2);
  await choose(page, page.getByRole("combobox", { name: "Niveau" }), "5 · critique");
  await expect(page.getByText(/attend votre validation avant/)).toBeVisible();
  await expect(page.getByRole("list", { name: /^Modèles du niveau 5/ })).toContainText("top-provider/top@1");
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

test("a level 5 task is validated with its creation, by keyboard", async ({ page }) => {
  await open(page, "#/tasks/new");
  await page.getByRole("textbox", { name: "Titre" }).fill("A title");
  await page.getByRole("textbox", { name: "Consignes" }).fill("Do it.");
  await choose(page, page.getByRole("combobox", { name: "Niveau" }), "5 · critique");
  const box = page.getByRole("checkbox", { name: /^Je valide maintenant/ });
  await expect(box).not.toBeChecked();
  await box.focus();
  await page.keyboard.press("Space");
  await expect(box).toBeChecked();
  expect(await axeViolations(page)).toEqual([]);
  await page.getByRole("button", { name: "Créer la tâche" }).focus();
  await page.keyboard.press("Enter");
  await expect(page.getByText("Tâche validée.")).toBeVisible();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("A title");
  await expect(page.getByRole("button", { name: "Valider le niveau 5" })).toHaveCount(0);
});

test("on a remote orchestrator, the operator key is asked for, by keyboard", async ({ page }) => {
  await open(page, "#/orchestrator/projects");
  await page.getByRole("button", { name: "Service sur dev-server-1 : déplacer demo-api" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Basculer" }).click();
  await expect(page.getByText("Orchestrateur de demo-api : service sur dev-server-1.")).toBeAttached();
  await page.evaluate(() => (location.hash = "#/tasks/dev-server-1%2Ft-4"));

  const button = page.getByRole("button", { name: "Valider le niveau 5" });
  await button.focus();
  await page.keyboard.press("Enter");
  const field = page.getByLabel("Phrase secrète de la clé opérateur");
  await expect(field).toBeFocused();
  await expect(page.getByRole("dialog")).toContainText("dans le dépôt acme/demo-api");
  expect(await axeViolations(page)).toEqual([]);
  await field.fill("wrong");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("dialog").getByRole("alert")).toContainText("n'ouvre pas la clé opérateur");
  await expect(field).toBeFocused();
  await field.fill("made up");
  await page.keyboard.press("Enter");
  await expect(page.getByText(/^Validation enregistrée/)).toBeVisible();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  // Recorded, and not read by the orchestrator yet: the button is still there, and has the focus.
  await expect(button).toBeFocused();
});
