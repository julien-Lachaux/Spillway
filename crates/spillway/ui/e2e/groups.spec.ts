import { axeViolations, expect, open, test, title } from "./fixtures";

test("a group without a context is created with the keyboard", async ({ page }) => {
  await open(page, "#/groups");
  await page.getByRole("link", { name: "Nouveau groupe" }).press("Enter");
  const form = page.getByRole("dialog");
  await form.getByLabel("Nom").fill("demo-api");
  await expect(form.getByText("Un groupe ou un projet porte déjà ce nom.")).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
  await form.getByLabel("Nom").fill("shop");
  await form.getByLabel("Description").fill("Boutique et son API");
  await form.getByLabel("Description").press("Enter");
  await expect(title(page)).toHaveText("shop");
  await expect(page.getByText("Boutique et son API")).toBeVisible();
  await expect(page.getByText(/^Aucun dépôt de contexte partagé/)).toBeVisible();
});

test("a group gets a context, whose key is added before it is cloned", async ({ page }) => {
  await open(page, "#/groups/tools");
  // One environment is behind: saving again brings it up to date.
  const places = page.getByRole("region", { name: "Le groupe tools sur chaque environnement" });
  await expect(places.getByRole("row", { name: /dev-server-2/ })).toContainText("Absent");
  await page.getByRole("link", { name: "Modifier le groupe tools" }).press("Enter");
  const context = page.getByLabel(/contexte partagé/);
  await context.fill("not a repository");
  await expect(page.getByText("Format attendu : propriétaire/dépôt.")).toBeVisible();
  await context.fill("acme/new-context");
  await context.press("Enter");
  await expect(page.getByText("SHA256:made-up-tools-key")).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
  await page.getByRole("link", { name: "Voir le groupe" }).press("Enter");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await page.getByRole("button", { name: "Cloner le contexte sur local" }).press("Enter");
  await expect(page.getByText("https://github.com/acme/new-context/settings/keys/new")).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
  await page.getByRole("button", { name: "Clé ajoutée, cloner" }).press("Enter");
  await expect(places.getByRole("row", { name: /local/ })).toContainText("Cloné, commit 0123456");
});

test("the operator chooses when the environments differ, and nothing is fetched before", async ({ page }) => {
  await open(page, "#/groups/site");
  await expect(page.getByRole("button", { name: /contexte sur/ })).toHaveCount(0);
  await page.getByRole("link", { name: "Choisir la bonne version" }).press("Enter");
  const form = page.getByRole("dialog");
  await form.getByRole("button", { name: "Enregistrer" }).press("Enter");
  // The browser asks for the choice.
  await expect(form).toBeVisible();
  await form.getByRole("radio", { name: /site-context/ }).press("Space");
  await expect(form.getByLabel(/contexte partagé/)).toHaveValue("acme/site-context");
  await form.getByRole("button", { name: "Enregistrer" }).press("Enter");
  await expect(form).toHaveCount(0);
  await expect(page.getByText("Différent selon les environnements")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Cloner le contexte sur dev-server-1" })).toBeVisible();
});
