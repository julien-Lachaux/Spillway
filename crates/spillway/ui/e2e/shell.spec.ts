import { axeViolations, expect, open, test, title } from "./fixtures";

test("goes back, by the button and by the browser, and says where the screen sits", async ({ page }) => {
  await open(page, "#/environments");
  const back = page.getByRole("button", { name: "Retour à l'écran précédent" });
  await expect(back).toHaveCount(0);
  await page.getByRole("main").getByRole("link", { name: "dev-server-1" }).click();
  await expect(page.getByRole("navigation", { name: "Fil d'Ariane" })).toContainText("Environnements");
  await back.press("Enter");
  await expect(title(page)).toHaveText("Environnements");
  await expect(back).toHaveCount(0);
  await page.goForward();
  await expect(back).toBeVisible();
  await page.goBack();
  await expect(title(page)).toHaveText("Environnements");
  await expect(back).toHaveCount(0);
});

test("under 1000 px the sidebar keeps its icons, and their names", async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 700 });
  await open(page, "#/overview");
  const menu = page.getByRole("navigation", { name: "Sections" });
  expect((await menu.boundingBox())!.width).toBeLessThan(80);
  await menu.getByRole("link", { name: "Environnements" }).click();
  await expect(title(page)).toHaveText("Environnements");
  await expect(menu.getByRole("link", { name: "Environnements" })).toHaveAttribute("aria-current", "page");
  expect(await axeViolations(page)).toEqual([]);
  await page.setViewportSize({ width: 1200, height: 700 });
  expect((await menu.boundingBox())!.width).toBeGreaterThan(120);
});

test("the rail lights up, unless reduced motion is asked", async ({ page }) => {
  const animation = () =>
    page
      .locator(".sidebar a[aria-current='page']")
      .evaluate((a) => getComputedStyle(a, "::before").animationName);
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await open(page, "#/overview");
  expect(await animation()).toBe("ignite");
  await page.emulateMedia({ reducedMotion: "reduce" });
  expect(await animation()).toBe("none");
});

test("the bell opens with the keyboard and gives the focus back", async ({ page }) => {
  await open(page, "#/overview");
  const bell = page.getByRole("button", { name: /^Notifications, \d+ non lue/ });
  await bell.press("Enter");
  const popover = page.getByRole("dialog");
  await expect(popover).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(popover).toHaveCount(0);
  await expect(bell).toBeFocused();
  await bell.press("Enter");
  await popover.getByRole("link", { name: "Voir toutes les notifications" }).press("Enter");
  await expect(title(page)).toHaveText("Notifications");
  await expect(title(page)).toBeFocused();
});

test("n opens a new workspace, ? the shortcuts, and the palette both", async ({ page }) => {
  await open(page, "#/overview");
  await page.keyboard.press("n");
  await expect(title(page)).toHaveText("Nouvel atelier");
  // A form is a dialog, where the shortcuts are not heard.
  await page.keyboard.press("Escape");
  await expect(title(page)).toHaveText("Aperçu");
  await page.keyboard.press("?");
  await expect(page.getByRole("heading", { level: 2, name: "Raccourcis clavier" })).toBeFocused();

  await page.keyboard.press("Control+k");
  await page.getByRole("combobox").fill("nouvel atelier");
  await page.keyboard.press("Enter");
  await expect(title(page)).toHaveText("Nouvel atelier");
});

test("a message stays over the next screen, then leaves", async ({ page }) => {
  await open(page, "#/environments/local");
  await page.getByRole("button", { name: "Vérifier la connexion" }).press("Enter");
  const said = page.getByRole("status").getByText("Vérifications refaites.");
  await expect(said).toBeVisible();
  // Held by the pointer: the scan may take longer than the message stays.
  await said.hover();
  expect(await axeViolations(page)).toEqual([]);
  await page.getByRole("navigation", { name: "Sections" }).getByRole("link", { name: "Journal" }).click();
  await expect(said).toBeVisible();
  await expect(said).toHaveCount(0, { timeout: 10_000 });
});

test("a step of the first launch is skipped, resumed, and the launch finished", async ({ page }) => {
  await open(page, "#/welcome");
  const skip = page.getByRole("button", { name: "Passer cette étape : Lier un compte GitHub" });
  await skip.press("Enter");
  const resume = page.getByRole("button", { name: "Reprendre cette étape : Lier un compte GitHub" });
  await expect(resume).toBeFocused();
  await expect(page.getByText("Passée", { exact: true })).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
  await resume.press("Enter");
  await expect(skip).toBeFocused();
  await page.getByRole("button", { name: "Terminer : ne plus ouvrir au démarrage" }).press("Enter");
  await expect(title(page)).toHaveText("Aperçu");
});
