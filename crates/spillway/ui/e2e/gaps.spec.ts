import { axeViolations, expect, open, test, title } from "./fixtures";

const shots = process.env.E2E_SHOTS;

test("the command palette searches and goes there by keyboard", async ({ page }, info) => {
  await open(page, "#/overview");
  await page.keyboard.press("Control+k");
  const field = page.getByRole("combobox");
  await expect(field).toBeFocused();
  if (shots) await page.screenshot({ path: `${shots}/${info.project.name}/palette.png` });
  expect(await axeViolations(page)).toEqual([]);
  // The category stays in sight above what the arrows reach, in both directions.
  const chosen = page.locator('[role="option"][aria-selected="true"]');
  for (const [key, times] of [["ArrowDown", 22], ["ArrowUp", 14]] as const) {
    for (let i = 0; i < times; i++) await page.keyboard.press(key);
    const [entry, category] = await chosen.evaluate((one) => {
      const list = one.closest('[role="listbox"]')!.getBoundingClientRect();
      const box = one.getBoundingClientRect();
      const name = one.closest('[role="group"]')!.querySelector(".category")!.getBoundingClientRect();
      return [{ top: box.top, inside: box.bottom <= list.bottom + 1 }, { bottom: name.bottom, inside: name.top >= list.top - 1 }];
    });
    expect(entry.inside && category.inside).toBe(true);
    expect(entry.top).toBeGreaterThanOrEqual(category.bottom - 1);
  }
  expect(await axeViolations(page)).toEqual([]);
  // Focus stays in the dialog.
  await page.keyboard.press("Tab");
  await expect(page.getByRole("dialog").locator(":focus")).toHaveCount(1);
  await field.fill("demo-api");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(title(page)).toHaveText("demo-api");
  await expect(title(page)).toBeFocused();

  const search = page.getByRole("button", { name: "Chercher ou agir" });
  await search.click();
  await page.keyboard.press("Escape");
  await expect(search).toBeFocused();
});

test("creates a task, then shows it", async ({ page }) => {
  await open(page, "#/tasks");
  await page.keyboard.press("t");
  await expect(title(page)).toHaveText("Nouvelle tâche");
  await page.getByRole("button", { name: "Créer la tâche" }).click();
  // The browser holds back an empty form.
  await expect(title(page)).toHaveText("Nouvelle tâche");
  await page.getByLabel("Titre").fill("Add a footer");
  await page.getByLabel("Consignes").fill("Made-up instructions.");
  await page.getByRole("button", { name: "Créer la tâche" }).click();
  await expect(title(page)).toHaveText("Add a footer");
});

test("moves a project once confirmed", async ({ page }) => {
  await open(page, "#/orchestrator/projects");
  await page.getByRole("button", { name: "Service sur dev-server-1 : déplacer demo-site" }).click();
  await page.getByRole("alertdialog").getByRole("checkbox").check();
  await page.getByRole("alertdialog").getByRole("button", { name: "Basculer" }).click();
  await expect(page.getByText("Orchestrateur de demo-site : service sur dev-server-1.")).toBeAttached();
  const card = page.locator("section").filter({ has: page.getByRole("link", { name: "demo-site", exact: true }) });
  await expect(card).toContainText("Service sur dev-server-1");
});

test("stops one project with the keyboard, the others staying active", async ({ page }) => {
  await open(page, "#/orchestrator/projects");
  const card = (name: string) =>
    page.locator("section").filter({ has: page.getByRole("link", { name, exact: true }) });
  await page.getByRole("button", { name: "Arrêté : arrêter l'orchestrateur de demo-site" }).press("Enter");
  const dialog = page.getByRole("alertdialog");
  await expect(dialog).toContainText("ne seront plus distribuées");
  expect(await axeViolations(page)).toEqual([]);
  await dialog.getByRole("checkbox").press("Space");
  await dialog.getByRole("button", { name: "Arrêter l'orchestrateur" }).press("Enter");
  await expect(card("demo-site").locator(".badge")).toHaveText("Arrêté");
  await expect(card("demo-api").locator(".badge")).toHaveText("Actif");
  expect(await axeViolations(page)).toEqual([]);
});

test("rebinds a key, which then works", async ({ page }) => {
  await open(page, "#/configuration/shortcuts");
  await page.getByRole("button", { name: "Modifier : Aller à Environnements" }).click();
  const field = page.getByLabel("Touche pour Aller à Environnements");
  await field.fill("a");
  await field.press("Enter");
  await expect(page.getByRole("alert")).toContainText("déjà prise");
  await expect(field).toHaveValue("e");
  expect(await axeViolations(page)).toEqual([]);
  await field.fill("z");
  await field.press("Enter");
  await expect(page.getByText("Touche « z » enregistrée")).toBeVisible();
  await title(page).focus();
  await page.keyboard.press("g");
  await page.keyboard.press("z");
  await expect(title(page)).toHaveText("Environnements");
});

for (const width of [1280, 800]) {
  test(`the status bar holds on one line at ${width} px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    await open(page, "#/overview");
    const bar = page.getByRole("contentinfo", { name: "État des environnements" });
    await expect(bar).toContainText("dev-server-2 injoignable");
    expect((await bar.boundingBox())!.height).toBe(26);
    for (const kept of [bar.getByText(/^Orchestrateur/), bar.locator(".client-version")]) {
      const box = (await kept.boundingBox())!;
      expect(box.x + box.width).toBeLessThanOrEqual(width);
    }
    // At the usual width, every environment is there whole.
    const cut = await bar.locator(".envs").evaluate((element) => element.scrollWidth - element.clientWidth);
    if (width === 1280) expect(cut).toBeLessThanOrEqual(1);
  });
}

test("the status bar never hides the focused control", async ({ page }) => {
  await page.setViewportSize({ width: 1000, height: 500 });
  await open(page, "#/configuration");
  const bar = page.getByRole("contentinfo", { name: "État des environnements" });
  await expect(bar).toContainText("dev-server-2 injoignable");
  for (let stop = 0; stop < 40; stop++) {
    await page.keyboard.press("Tab");
    const hidden = () => page.evaluate(() => {
      const element = document.activeElement as HTMLElement;
      // The sidebar is beside the bar, not under it.
      if (!element.closest("main")) return false;
      const top = document.querySelector("footer.statusbar")!.getBoundingClientRect().top;
      // Entirely hidden (WCAG 2.4.11): a tall table cannot fit whole.
      return element.getBoundingClientRect().top >= top;
    });
    await expect.poll(hidden, { message: `stop ${stop}` }).toBe(false);
  }
});

test("shows the licence of the bundled fonts", async ({ page }) => {
  await open(page, "#/configuration/versions");
  await page.getByText("Licence de IBM Plex Mono (SIL OFL 1.1)").click();
  await expect(page.getByRole("region", { name: "Licence de IBM Plex Mono (SIL OFL 1.1)" })).toContainText(
    "SIL OPEN FONT LICENSE Version 1.1",
  );
  expect(await axeViolations(page)).toEqual([]);
});

test("chooses what the system is told with the keyboard", async ({ page }) => {
  await open(page, "#/notifications");
  await page.getByRole("link", { name: "Réglages des notifications" }).press("Enter");
  const tasks = page.getByRole("switch", { name: "Une tâche se termine" });
  await expect(tasks).toBeChecked();
  await tasks.press("Space");
  await expect(tasks).not.toBeChecked();
  await expect(tasks).toBeFocused();
  const commands = page.getByRole("switch", { name: "Une commande attend votre accord" });
  await expect(commands).toBeChecked();
  await commands.press("Space");
  await expect(commands).not.toBeChecked();
  await expect(page.getByRole("switch", { name: "Une mise à jour est disponible" })).not.toBeChecked();

  const background = page.getByRole("switch", { name: "Rester en arrière-plan quand on ferme la fenêtre" });
  await expect(background).toBeChecked();
  const icon = page.getByRole("switch", { name: "Afficher l'icône dans la zone de notification" });
  await icon.press("Enter");
  await expect(background).toHaveAttribute("aria-disabled", "true");
  await expect(background).not.toBeChecked();
  await expect(background).toHaveAccessibleDescription("Activez d'abord l'icône dans la zone de notification.");
  await expect(page.getByRole("img", { name: /^Aperçu du menu/ })).toHaveCount(0);

  await page.getByRole("button", { name: "Tester une notification" }).press("Enter");
  await expect(page.getByRole("status").filter({ hasText: "Notification envoyée" })).toBeVisible();
});
