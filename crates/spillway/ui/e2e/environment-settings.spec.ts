import type { Page } from "@playwright/test";

import { axeViolations, choose, expect, open, test } from "./fixtures";

const dialog = (page: Page) => page.getByRole("dialog");
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });

async function shot(page: Page, project: string, name: string): Promise<void> {
  if (!process.env.E2E_SHOTS) return;
  await page.screenshot({ path: `${process.env.E2E_SHOTS}/${project}/${name}.png`, fullPage: true });
}

test("changes the roles of this workstation by keyboard, and gets the focus back", async ({ page }, info) => {
  await open(page, "#/environments/local");
  const trigger = button(page, "Modifier les rôles");
  await trigger.focus();
  await page.keyboard.press("Enter");
  await expect(dialog(page)).toContainText("pas de service root");
  await dialog(page).getByRole("checkbox", { name: "Orchestrateur" }).focus();
  await page.keyboard.press("Space");
  await shot(page, info.project.name, "roles-dialog");
  expect(await axeViolations(page)).toEqual([]);
  await button(page, "Appliquer").press("Enter");
  await expect(dialog(page)).toHaveCount(0);
  await expect(page.getByText("Rôles de local mis à jour.")).toBeVisible();
  await expect(trigger).toBeFocused();
});

test("shows a refusal under the role it concerns", async ({ page }, info) => {
  await open(page, "#/environments/dev-server-1");
  await button(page, "Modifier les rôles").click();
  await dialog(page).getByRole("checkbox", { name: "Dev" }).uncheck();
  await expect(dialog(page)).toContainText("Dev ne peut pas être retiré");
  await expect(button(page, "Appliquer")).toHaveAttribute("aria-disabled", "true");
  await shot(page, info.project.name, "roles-refused");
  expect(await axeViolations(page)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(dialog(page)).toHaveCount(0);
});

test("offers the runner through the drop-down of the dialog", async ({ page }, info) => {
  await open(page, "#/environments/dev-server-1");
  await button(page, "Modifier le runner").click();
  await choose(page, dialog(page).getByRole("combobox", { name: "Runner" }), "Aucun : exécuter les runs ici");
  await shot(page, info.project.name, "runner-dialog");
  expect(await axeViolations(page)).toEqual([]);
});

test("sets the Git identity without showing an address afterwards", async ({ page }, info) => {
  await open(page, "#/environments/dev-server-1");
  await button(page, "Configurer l'identité Git").click();
  await dialog(page).getByLabel("E-mail GitHub").fill("first@example.com");
  await dialog(page).getByLabel("E-mail GitLab").fill("not an address");
  await expect(dialog(page)).toContainText("Cette adresse n'est pas acceptée");
  await shot(page, info.project.name, "identity-dialog");
  expect(await axeViolations(page)).toEqual([]);
  await dialog(page).getByLabel("E-mail GitLab").fill("second@example.com");
  await button(page, "Enregistrer").click();
  await expect(page.getByText("Identité Git enregistrée.")).toBeVisible();
  await expect(page.locator("body")).not.toContainText("first@example.com");
});

test("checks an environment from its row", async ({ page }, info) => {
  await open(page, "#/environments");
  await button(page, "Vérifier la connexion de local").click();
  await expect(page.getByText("Vérifications refaites.")).toBeVisible();
  await shot(page, info.project.name, "environments-list");
  expect(await axeViolations(page)).toEqual([]);
});

test("asks the roles of a new environment", async ({ page }, info) => {
  await open(page, "#/add-environment");
  await page.getByLabel("Nom de l'environnement").fill("dev-9");
  await page.getByLabel("Adresse SSH").fill("agent@dev-9");
  await page.getByRole("checkbox", { name: /^Dev/ }).check();
  await shot(page, info.project.name, "add-environment-roles");
  expect(await axeViolations(page)).toEqual([]);
});

test("warns before the roles of a new environment remove one", async ({ page }, info) => {
  await open(page, "#/add-environment");
  await page.getByLabel("Nom de l'environnement").fill("dev-9");
  await page.getByLabel("Adresse SSH").fill("agent@orchestrator-9");
  await page.getByRole("checkbox", { name: /^Dev/ }).check();
  await button(page, "Tester la connexion").click();
  await page.getByRole("checkbox", { name: /Cette empreinte/ }).check();
  await button(page, "Ajouter").click();
  await expect(dialog(page)).toContainText("elle retirerait Orchestrateur");
  await expect(button(page, "Garder les rôles en place")).toBeFocused();
  await shot(page, info.project.name, "add-environment-replace");
  expect(await axeViolations(page)).toEqual([]);
  await button(page, "Garder les rôles en place").press("Enter");
  await expect(dialog(page)).toHaveCount(0);
});
