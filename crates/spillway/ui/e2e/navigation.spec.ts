import type { Page } from "@playwright/test";

import { expect, loaded, open, test, title, choose } from "./fixtures";

const sections: [string, string, string][] = [
  ["a", "overview", "Aperçu"],
  ["e", "environments", "Environnements"],
  ["r", "groups", "Groupes"],
  ["p", "projects", "Projets"],
  ["u", "runners", "Runners"],
  ["o", "orchestrator", "Orchestrateur"],
  ["n", "notifications", "Notifications"],
  ["j", "journal", "Journal"],
  ["l", "rules", "Règles"],
  ["c", "configuration", "Configuration"],
  ["d", "docs", "Documentation"],
];

const menu = (page: Page) => page.getByRole("navigation", { name: "Sections" });
const fragment = (page: Page) => new URL(page.url()).hash;

test("the sidebar reaches every section and names the current one", async ({ page }) => {
  await open(page, "#/overview");
  for (const [, screen, name] of [...sections.slice(1), sections[0]!]) {
    await menu(page).getByRole("link", { name }).click();
    await expect(title(page)).toHaveText(name);
    await expect(title(page)).toBeFocused();
    expect(fragment(page)).toBe(`#/${screen}`);
    await expect(menu(page).locator("[aria-current='page']")).toContainText(name);
  }
});

test("an unknown address leads to the overview", async ({ page }) => {
  await open(page, "#/nothing/%E0%A4%A");
  await expect(title(page)).toHaveText("Aperçu");
});

test("the old addresses of the list of the workspaces lead to the projects", async ({ page }) => {
  for (const hash of ["#/workspaces", "#/workspaces/new"]) {
    await open(page, hash);
    await expect(title(page)).toHaveText("Projets");
    await expect(menu(page).locator("[aria-current='page']")).toContainText("Projets");
  }
});

test("a workspace leads back to its project", async ({ page }) => {
  await open(page, "#/workspaces/local%2Fdemo-site-fix-login");
  await page.getByRole("navigation", { name: "Fil d'Ariane" }).getByRole("link", { name: "demo-site" }).press("Enter");
  await expect(title(page)).toHaveText("demo-site");
  await expect(title(page)).toBeFocused();
});

test("goes from a list to a detail and back, and follows the history", async ({ page }) => {
  await open(page, "#/environments");
  const main = page.getByRole("main");
  await main.getByRole("link", { name: "dev-server-1", exact: true }).click();
  await expect(title(page)).toHaveText("dev-server-1");
  await page.getByRole("navigation", { name: "Fil d'Ariane" }).getByRole("link", { name: "Environnements" }).click();
  await expect(title(page)).toHaveText("Environnements");
  await page.goBack();
  await expect(title(page)).toHaveText("dev-server-1");
  await page.goForward();
  await expect(title(page)).toHaveText("Environnements");

  await menu(page).getByRole("link", { name: "Projets" }).click();
  await main.getByRole("link", { name: "demo-site", exact: true }).click();
  await main.getByRole("link", { name: "fix/login", exact: true }).click();
  await expect(title(page)).toHaveText("fix/login");

  await menu(page).getByRole("link", { name: "Aperçu" }).click();
  await main.getByRole("link", { name: "Voir la tâche : Tâche en échec : Export the list" }).click();
  await expect(title(page)).toHaveText("Export the list");
});

/**
 * Through the sidebar. The click does not wait for the new screen, and the one being left may
 * have a filter of the same name: its title comes first.
 */
async function show(page: Page, name: string): Promise<void> {
  await menu(page).getByRole("link", { name }).click();
  await expect(title(page)).toHaveText(name);
  await loaded(page);
}

test("filters the lists", async ({ page }) => {
  await open(page, "#/tasks");
  await choose(page, page.getByLabel("État", { exact: true }), "En échec");
  await expect(page.getByRole("status").filter({ hasText: "1 tâche" })).toBeVisible();
  await expect(page.getByRole("link", { name: "Export the list" })).toBeVisible();

  await show(page, "Journal");
  await choose(page, page.getByLabel("Environnement", { exact: true }), "dev-server-1");
  await expect(page.getByRole("list", { name: "Journal" }).getByRole("listitem")).toHaveCount(3);
  await choose(page, page.getByLabel("Type d'événement", { exact: true }), "Atelier");
  await expect(page.getByRole("list", { name: "Journal" }).getByRole("listitem")).toHaveCount(2);
  await choose(page, page.getByLabel("Gravité", { exact: true }), "Erreur");
  await expect(page.getByRole("list", { name: "Journal" }).getByText("Atelier feat/export : en échec")).toBeVisible();
});

test.describe("g then a letter", () => {
  async function go(page: Page, letter: string): Promise<void> {
    await page.keyboard.press("g");
    await page.keyboard.press(letter);
  }

  test("goes to each section", async ({ page }) => {
    await open(page, "#/overview");
    for (const [letter, screen, name] of [...sections.slice(1), sections[0]!]) {
      await go(page, letter);
      await expect(title(page)).toHaveText(name);
      expect(fragment(page)).toBe(`#/${screen}`);
    }
  });

  test("does nothing with a modifier, after too long, or in a form field", async ({ page }) => {
    await open(page, "#/tasks");
    await page.keyboard.press("Control+g");
    await page.keyboard.press("e");
    await page.keyboard.press("g");
    // The letter is awaited for 1.5 s.
    await page.waitForTimeout(1700);
    await page.keyboard.press("e");
    await page.getByLabel("État", { exact: true }).focus();
    await go(page, "e");
    await expect(title(page)).toHaveText("Tâches");
    expect(fragment(page)).toBe("#/tasks");
  });

  test("can be turned off, then on again", async ({ page }) => {
    await open(page, "#/configuration/shortcuts");
    const box = page.getByRole("checkbox", { name: /Activer les raccourcis/ });
    await box.uncheck();
    await title(page).focus();
    await go(page, "e");
    // Nothing to wait for: leave the time a navigation would take.
    await page.waitForTimeout(300);
    expect(fragment(page)).toBe("#/configuration/shortcuts");

    await box.check();
    await title(page).focus();
    await go(page, "e");
    await expect(title(page)).toHaveText("Environnements");
  });
});
