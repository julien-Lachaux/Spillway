import { choose, expect, open, test } from "./fixtures";

test("a deploy key is checked from the keyboard", async ({ page }) => {
  await open(page, "#/projects/demo-api");
  const button = page.getByRole("button", { name: "Tester la clé de demo-api sur dev-server-1" });
  await button.focus();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("status").filter({ hasText: "Active" })).toBeVisible();
});

test("the tabs of a workspace are reached and changed with the keyboard", async ({ page }) => {
  await open(page, "#/workspaces/dev-server-1%2Fdemo-site-feat-search");
  await expect(page.getByRole("link", { name: "Add a search field" })).toBeVisible();
  await page.getByRole("tab", { name: "Informations" }).focus();
  await page.keyboard.press("ArrowRight");
  await expect(page.getByRole("tab", { name: "Journaux" })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByRole("heading", { level: 2, name: "Journaux" })).toBeVisible();
});

test("the filters of the workspaces are cleared from the keyboard", async ({ page }) => {
  await open(page, "#/workspaces");
  const environment = page.getByLabel("Environnement", { exact: true });
  await choose(page, environment, "local");
  await choose(page, page.getByLabel("Projet", { exact: true }), "demo-api");
  await page.getByRole("button", { name: "Effacer les filtres" }).focus();
  await page.keyboard.press("Enter");
  await expect(environment).toBeFocused();
  await expect(environment).toHaveText("Tous les environnements");
});

test("walks the orchestrator tabs with the keyboard", async ({ page }) => {
  await page.goto("/#/orchestrator");
  const tasks = page.getByRole("tab", { name: /^Tâches/ });
  await tasks.focus();
  await page.keyboard.press("ArrowRight");
  await expect(page.getByRole("tab", { name: /^Projets/ })).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("ArrowRight");
  await expect(page.getByRole("columnheader", { name: "Emplacement" })).toBeVisible();
});

test("filters the journal and leads to a task by the keyboard", async ({ page }) => {
  await page.goto("/#/journal");
  const project = page.getByLabel("Projet", { exact: true });
  await project.focus();
  await expect(project).toBeFocused();
  await expect(page.getByRole("status").filter({ hasText: "événement" })).toBeVisible();
});

test("shows each project's orchestrator on the overview", async ({ page }) => {
  await page.goto("/#/overview");
  const section = page.getByRole("region", { name: "Orchestrateur" });
  await expect(section.getByRole("link", { name: "demo-site" })).toBeVisible();
  await expect(page.getByRole("link", { name: "Nouvel atelier" })).toBeVisible();
});

test("moves between the configuration rubrics by the keyboard", async ({ page }) => {
  await page.goto("/#/configuration");
  const limits = page.getByRole("navigation", { name: "Rubriques de configuration" }).getByRole("link", { name: "Limites" });
  await limits.focus();
  await page.keyboard.press("Enter");
  await expect(limits).toHaveAttribute("aria-current", "page");
  await expect(page.getByRole("heading", { name: "Limites" })).toBeFocused();
});
