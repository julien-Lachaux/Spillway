import type { Locator, Page } from "@playwright/test";

import { axeViolations, expect, open, test, title } from "./fixtures";

const panel = (page: Page) => page.getByRole("complementary", { name: "Aide de cet écran" });
const button = (page: Page) => page.getByRole("button", { name: "Aide de cet écran", exact: true });
const shots = process.env.E2E_SHOTS;

test("the guide is read, searched and followed without a network", async ({ page, context }) => {
  await open(page, "#/overview");
  // Chromium asks for the icon of the tab at each change of address: the application has no tab.
  await page.evaluate(() => document.querySelectorAll("link[rel~=icon]").forEach((icon) => icon.remove()));
  await context.setOffline(true);
  await page.keyboard.press("g");
  await page.keyboard.press("d");
  await expect(title(page)).toHaveText("Documentation");
  const list = page.getByRole("navigation", { name: "Pages de la documentation" });
  await list.getByRole("textbox").fill("cle de deploiement");
  await list.getByRole("link", { name: "Régler un dépôt" }).click();
  const article = page.getByRole("article");
  await expect(article.getByRole("heading", { level: 2 })).toBeFocused();
  await expect(article).toContainText("Allow write access");
  await article.getByRole("button", { name: "English" }).click();
  await expect(article.getByRole("heading", { level: 2 })).toHaveText("Set up a repository");
  await article.getByRole("button", { name: "Français" }).click();

  await list.getByRole("textbox").fill("installation et mises");
  await list.getByRole("link", { name: "Installation et mises à jour" }).click();
  await expect(article).toContainText("Pas de connexion");
  expect(await axeViolations(page)).toEqual([]);
  await context.setOffline(false);
  await expect(article.getByRole("button", { name: "Ouvrir en ligne" })).toBeVisible();
});

test("the help panel opens beside the screen, which stays usable, and gives the focus back", async ({ page }, info) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await open(page, "#/environments/dev-server-1");
  await button(page).click();
  await expect(panel(page).getByRole("heading", { level: 2, name: "Environnements" })).toBeFocused();
  const [side, main] = [(await panel(page).boundingBox())!, (await page.getByRole("main").boundingBox())!];
  expect(side.width).toBe(420);
  expect(main.x + main.width).toBeLessThanOrEqual(side.x + 1);
  // Under the bar of the window, which it leaves whole.
  const bar = (await page.locator("header.topbar").boundingBox())!;
  expect(side.y).toBeCloseTo(bar.y + bar.height, 0);
  expect(await axeViolations(page)).toEqual([]);
  if (shots) await page.screenshot({ path: `${shots}/${info.project.name}/help-panel.png` });

  await page.getByRole("navigation", { name: "Sections" }).getByRole("link", { name: "Règles" }).click();
  await expect(title(page)).toBeFocused();
  await expect(panel(page).getByRole("heading", { level: 2 })).toHaveText("Règles");
  await page.keyboard.press("Escape");
  await expect(panel(page)).toHaveCount(0);
  await expect(button(page)).toBeFocused();
});

test("Escape closes what is above the panel first", async ({ page }) => {
  await open(page, "#/workspaces");
  await button(page).click();
  await page.keyboard.press("Control+k");
  await expect(page.getByRole("dialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(panel(page)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(panel(page)).toHaveCount(0);
});

for (const [width, height] of [[900, 800], [640, 400], [320, 500]] as const) {
  test(`the panel fits a window of ${width} px`, async ({ page }, info) => {
    await page.setViewportSize({ width, height });
    await open(page, "#/journal");
    await button(page).click();
    const side = (await panel(page).boundingBox())!;
    expect(side.x).toBeGreaterThanOrEqual(0);
    expect(side.x + side.width).toBeLessThanOrEqual(width);
    const body = panel(page).locator(".help-body");
    expect(await body.evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThanOrEqual(0);
    expect(await axeViolations(page)).toEqual([]);
    if (shots) await page.screenshot({ path: `${shots}/${info.project.name}/help-panel-${width}.png` });
    await panel(page).getByRole("button", { name: "Fermer l'aide" }).click();
    await expect(button(page)).toBeFocused();
  });
}

test("a dialog and the guided steps open over the help", async ({ page }) => {
  // Read from the styles: the page under a dialog ignores the pointer, so the panel is never
  // "the element at this point", even when it hides the dialog.
  const layer = (of: Locator) => of.evaluate((e) => Number(getComputedStyle(e).zIndex));
  await open(page, "#/workspaces");
  await button(page).click();
  const help = page.locator(".help-panel");
  await expect(help).toBeVisible();
  const under = await layer(help);
  await page.getByRole("link", { name: "Nouvel atelier" }).click();
  await expect(page.getByRole("dialog")).toBeVisible();
  await expect(help).toBeVisible();
  expect(await layer(page.locator(".overlay"))).toBeGreaterThan(under);
  const dialog = await layer(page.getByRole("dialog"));
  expect(dialog).toBeGreaterThan(under);

  // The help stays open from one screen to the next.
  await open(page, "#/link-github");
  await expect(help).toBeVisible();
  await page.getByRole("button", { name: "Reprendre la configuration" }).press("Enter");
  const guide = await layer(page.locator(".guided"));
  expect(guide).toBeGreaterThan(under);
  expect(guide).toBeLessThan(dialog);
});

test("an error leads to what to do, and the panel to the section", async ({ page }) => {
  await open(page, "#/environments/dev-server-2");
  await page.getByRole("button", { name: "Que faire ?" }).first().click();
  await expect(panel(page).getByRole("heading", { name: "Un environnement" })).toBeFocused();
  await panel(page).getByRole("button", { name: "Ouvrir dans Documentation" }).click();
  await expect(title(page)).toHaveText("Documentation");
  await expect(page.getByRole("article").getByRole("heading", { name: "Un environnement" })).toBeFocused();
  await expect(panel(page)).toHaveCount(0);
});

for (const width of [1280, 620]) {
  test(`a guided step has its page beside it, in a window of ${width} px`, async ({ page }, info) => {
    await page.setViewportSize({ width, height: 800 });
    await open(page, "#/link-github");
    await page.getByRole("button", { name: "Reprendre la configuration" }).press("Enter");
    const help = page.getByRole("button", { name: "Aide pour cette étape" });
    await help.press("Enter");
    const side = page.getByRole("dialog").getByRole("complementary");
    await expect(side.getByRole("heading", { name: "Lier votre compte" })).toBeFocused();
    const box = (await side.boundingBox())!;
    expect(box.x + box.width).toBeCloseTo(width, 0);
    // Under the bar of the window, which stays to move and close it.
    expect(box.y + box.height).toBeCloseTo(800, 0);
    expect(box.y).toBeGreaterThan(0);
    const steps = page.locator(".guided-scroll");
    expect(await steps.evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThanOrEqual(0);
    // Beside the step with the room for both.
    if (width > 1000) expect((await steps.boundingBox())!.width).toBeCloseTo(width - box.width, 0);
    expect(await axeViolations(page)).toEqual([]);
    if (shots) await page.screenshot({ path: `${shots}/${info.project.name}/step-help-${width}.png` });
    await page.keyboard.press("Escape");
    await expect(side).toHaveCount(0);
    await expect(help).toBeFocused();
  });
}
