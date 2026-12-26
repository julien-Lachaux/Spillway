import { axeViolations, expect, open, test, title, choose } from "./fixtures";

test("an environment is added with the keyboard, after the fingerprint is confirmed", async ({ page }) => {
  await open(page, "#/add-environment");
  await page.getByLabel(/^Nom/).fill("dev-9");
  await page.getByLabel(/^Adresse/).fill("agent@dev-9");
  await page.getByLabel(/^Adresse/).press("Enter");
  await expect(page.getByText("SHA256:made-up-fingerprint-of-dev-9")).toBeVisible();
  const add = page.getByRole("button", { name: "Ajouter", exact: true });
  await expect(add).toHaveAttribute("aria-disabled", "true");
  expect(await axeViolations(page)).toEqual([]);
  await page.getByRole("checkbox", { name: /Cette empreinte/ }).press("Space");
  await add.press("Enter");
  await expect(title(page)).toHaveText("dev-9");
});

test("the GitHub App is changed with the keyboard, from the configuration", async ({ page }) => {
  await open(page, "#/configuration");
  await page.getByRole("button", { name: "Changer d'app" }).press("Enter");
  const field = page.getByLabel("Client ID");
  await expect(field).toBeFocused();
  expect(await axeViolations(page)).toEqual([]);
  await field.fill("Iv1.mine");
  await field.press("Enter");
  await expect(page.getByText("Iv1.mine")).toBeVisible();
  await expect(page.getByRole("button", { name: "Changer d'app" })).toBeFocused();
});

test("GitHub is linked, then a project is created", async ({ page }) => {
  await open(page, "#/link-github");
  await page.getByRole("button", { name: "Lier un compte" }).press("Enter");
  await expect(page.getByText("ABCD-1234")).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
  await expect(page.getByText("Compte lié : octo-example")).toBeVisible();
  // The fake client lives as long as the page: go on without loading it again.
  await page.getByRole("link", { name: "Ajouter un projet" }).press("Enter");
  await page.getByLabel("Nom du dépôt").fill("demo-new");
  await page.getByLabel("Nom du dépôt").press("Enter");
  await expect(page.getByText("ssh-ed25519 AAAAmade-up")).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
  await page.getByRole("button", { name: "J'ai ajouté la clé : vérifier" }).press("Enter");
  await expect(page.getByText("octo-example/demo-new est déployé sur local.")).toBeVisible();
});

test("a failed step is retried alone, and GitHub is unlinked, with the keyboard", async ({ page }) => {
  await open(page, "#/link-github");
  await page.getByRole("button", { name: "Lier un compte" }).press("Enter");
  await expect(page.getByText("Compte lié : octo-example")).toBeVisible();
  await page.getByRole("link", { name: "Ajouter un projet" }).press("Enter");
  await choose(page, page.getByLabel("Dépôt", { exact: true }), "Dépôt existant");
  await expect(page.getByRole("table", { name: "Dépôts accessibles" })).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
  await page.getByLabel(/propriétaire\/dépôt/).fill("acme/demo-flaky");
  await page.getByLabel(/propriétaire\/dépôt/).press("Enter");
  await page.getByRole("button", { name: "J'ai ajouté la clé : vérifier" }).press("Enter");
  await expect(page.getByRole("alert")).toContainText("cannot clone");
  expect(await axeViolations(page)).toEqual([]);
  await page.getByRole("button", { name: "Réessayer cette étape" }).press("Enter");
  await page.getByRole("button", { name: "Continuer le déploiement" }).press("Enter");
  await expect(page.getByText("acme/demo-flaky est déployé sur local.")).toBeVisible();

  // The same page goes on: the fake client keeps the link.
  await page.getByRole("link", { name: "Configuration" }).press("Enter");
  await page.getByRole("button", { name: "Délier le compte GitHub" }).press("Enter");
  const question = page.getByRole("alertdialog");
  expect(await axeViolations(page)).toEqual([]);
  await question.getByRole("button", { name: "Délier le compte GitHub" }).press("Enter");
  await expect(page.getByText("Aucun compte GitHub n'est lié.")).toBeVisible();
});
