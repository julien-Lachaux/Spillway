import { animationsOf, axeViolations, dragBy, expect, open, restAt, test, title } from "./fixtures";
import type { Page } from "@playwright/test";

test("goes back and forward, by the menu, the keys and the browser, and says where the screen sits", async ({ page }) => {
  await open(page, "#/environments");
  const back = page.getByRole("button", { name: "Retour à l'écran précédent" });
  const forward = page.getByRole("button", { name: "Écran suivant" });
  await expect(back).toHaveAttribute("aria-disabled", "true");
  await expect(forward).toHaveAttribute("aria-disabled", "true");
  await page.getByRole("main").getByRole("link", { name: "dev-server-1", exact: true }).click();
  await expect(page.getByRole("navigation", { name: "Fil d'Ariane" })).toContainText("Environnements");
  await back.press("Enter");
  await expect(title(page)).toHaveText("Environnements");
  await expect(back).toHaveAttribute("aria-disabled", "true");
  await forward.click();
  await expect(title(page)).toHaveText("dev-server-1");
  await page.keyboard.press("Alt+ArrowLeft");
  await expect(title(page)).toHaveText("Environnements");
  await page.keyboard.press("Alt+ArrowRight");
  await expect(title(page)).toHaveText("dev-server-1");
  await page.goBack();
  await expect(title(page)).toHaveText("Environnements");
  await expect(forward).toHaveAttribute("aria-disabled", "false");
});

test("the menu reads the data again, by its button and by F5, and stays on two lines at its pictures", async ({ page }) => {
  await open(page, "#/overview");
  const menu = page.getByRole("navigation", { name: "Sections" });
  await menu.getByRole("button", { name: "Actualiser" }).press("Enter");
  await expect(page.getByText("Données relues.")).toBeAttached();
  await page.keyboard.press("F5");
  await expect(title(page)).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
  await page.getByRole("separator", { name: "Largeur du menu" }).press("Home");
  await expect(menu).toHaveCSS("width", "60px");
  expect(await menu.getByRole("group").evaluate((e) => e.scrollWidth <= e.clientWidth)).toBe(true);
  expect(await axeViolations(page)).toEqual([]);
});

test("under 1000 px the sidebar keeps its icons, and their names", async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 700 });
  await open(page, "#/overview");
  const menu = page.getByRole("navigation", { name: "Sections" });
  expect((await menu.boundingBox())!.width).toBe(60);
  await menu.getByRole("link", { name: "Environnements" }).click();
  await expect(title(page)).toHaveText("Environnements");
  await expect(menu.getByRole("link", { name: "Environnements" })).toHaveAttribute("aria-current", "page");
  expect(await axeViolations(page)).toEqual([]);
  await page.setViewportSize({ width: 1200, height: 700 });
  // The view hears of the new width a moment after the window has it.
  await expect.poll(async () => (await menu.boundingBox())!.width).toBeGreaterThan(120);
});

test("the edge of the sidebar is dragged, down to its icons, and a double click brings it back", async ({ page }) => {
  await open(page, "#/overview");
  const menu = page.getByRole("navigation", { name: "Sections" });
  const edge = page.getByRole("separator", { name: "Largeur du menu" });
  await dragBy(page, edge, 30);
  await expect(menu).toHaveCSS("width", "258px");
  await dragBy(page, edge, 200);
  await expect(menu).toHaveCSS("width", "280px");
  await dragBy(page, edge, -130);
  await expect(menu).toHaveCSS("width", "184px");
  await expect(menu.locator("kbd").first()).toBeHidden();
  await dragBy(page, edge, -100);
  await expect(menu).toHaveCSS("width", "60px");
  expect(await menu.locator("ul").evaluate((e) => e.scrollWidth <= e.clientWidth)).toBe(true);
  expect(await axeViolations(page)).toEqual([]);
  await dragBy(page, edge, 170);
  await expect(menu).toHaveCSS("width", "230px");
  await edge.dblclick();
  await expect(menu).toHaveCSS("width", "228px");
});

test("the edge moves with the keys, and the width is found again when the application starts again", async ({ page }) => {
  await open(page, "#/overview");
  const menu = page.getByRole("navigation", { name: "Sections" });
  const edge = page.getByRole("separator", { name: "Largeur du menu" });
  await edge.press("End");
  await expect(menu).toHaveCSS("width", "280px");
  await edge.press("ArrowLeft");
  await expect(menu).toHaveCSS("width", "264px");
  await page.reload();
  await expect(title(page)).toBeVisible();
  await expect(menu).toHaveCSS("width", "264px");
  await edge.press("Home");
  await page.reload();
  await expect(title(page)).toBeVisible();
  await expect(menu).toHaveCSS("width", "60px");
  await edge.press("Enter");
  await expect(menu).toHaveCSS("width", "228px");
});

test("in a small window the sections scroll and the search stays in sight", async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 500 });
  await open(page, "#/overview");
  const menu = page.getByRole("navigation", { name: "Sections" });
  expect(await menu.locator("ul").evaluate((e) => e.scrollHeight > e.clientHeight)).toBe(true);
  await expect(menu.getByRole("button", { name: /^Chercher ou agir/ })).toBeInViewport({ ratio: 1 });
});

test("one bar moves and closes the window, on every screen and on the first launch", async ({ page }) => {
  await open(page, "#/overview");
  const logo = page.getByRole("img", { name: "Spillway" });
  await expect(logo).toBeVisible();
  // Drawn, not only asked for: the picture is served by the view itself.
  expect(await logo.evaluate((e: HTMLImageElement) => e.naturalWidth)).toBeGreaterThan(0);
  // Right of the menu, which reaches the top of the window.
  const menu = (await page.locator("nav#sidebar").boundingBox())!;
  expect(menu.y).toBe(0);
  expect((await logo.boundingBox())!.x).toBeGreaterThanOrEqual(menu.width);

  const asked = () => page.evaluate(() => document.documentElement.dataset.window);
  const controls = page.getByRole("group", { name: "Fenêtre" });
  await controls.getByRole("button", { name: "Réduire la fenêtre" }).press("Enter");
  expect(await asked()).toBe("minimize");
  await controls.getByRole("button", { name: "Agrandir la fenêtre" }).click();
  await controls.getByRole("button", { name: "Restaurer la fenêtre" }).click();
  expect(await asked()).toBe("restore");
  expect(await axeViolations(page)).toEqual([]);

  await open(page, "#/welcome");
  await expect(logo).toHaveCount(0);
  await controls.getByRole("button", { name: "Fermer la fenêtre" }).click();
  expect(await asked()).toBe("close");
  expect(await axeViolations(page)).toEqual([]);
});

test("the buttons of the window keep their place and answer under a dialog and beside the help", async ({ page }) => {
  await open(page, "#/overview");
  const close = page.getByRole("button", { name: "Fermer la fenêtre" });
  const place = await close.boundingBox();
  await page.locator("#help-button").click();
  await expect(page.locator("#help-panel")).toBeVisible();
  expect(await close.boundingBox()).toEqual(place);
  await page.keyboard.press("Control+k");
  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible();
  await page.mouse.click(place!.x + place!.width / 2, place!.y + place!.height / 2);
  expect(await page.evaluate(() => document.documentElement.dataset.window)).toBe("close");
  await expect(dialog).toBeVisible();
});

test("the first launch opens with the symbol and the font of the brand", async ({ page }) => {
  await open(page, "#/welcome");
  const symbol = page.locator(".wizard .symbol");
  await expect(symbol).toBeVisible();
  expect(await symbol.evaluate((e: HTMLImageElement) => e.naturalWidth)).toBeGreaterThan(0);
  // Decorative: the title beside it says the name.
  await expect(symbol).toHaveAttribute("alt", "");
  await expect(page.getByRole("heading", { level: 1 })).toHaveCSS("font-family", /^"?Rubik/);
  await page.evaluate(() => document.fonts.ready);
  expect(await page.evaluate(() => [...document.fonts].some((f) => /Rubik/.test(f.family) && f.status === "loaded"))).toBe(true);
});

test("a dialog covers the cells of a table that stay in place", async ({ page }) => {
  await open(page, "#/workspaces");
  const cell = page.getByRole("row", { name: /fix\/login/ }).getByRole("button").last();
  const { x, y, width, height } = (await cell.boundingBox())!;
  const onTop = () =>
    page.evaluate(([left, top]) => !!document.elementFromPoint(left, top)?.closest("table"), [x + width / 2, y + height / 2] as const);
  expect(await onTop()).toBe(true);
  await page.getByRole("link", { name: "Nouvel atelier" }).click();
  await expect(page.getByRole("dialog")).toBeVisible();
  expect(await onTop()).toBe(false);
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

test("the first launch is walked through with the keyboard, then finished", async ({ page }) => {
  await open(page, "#/welcome");
  await page.getByRole("button", { name: "Continuer" }).press("Enter");
  await expect(page.getByRole("heading", { level: 2, name: "Liez votre compte GitHub" })).toBeFocused();
  expect(await axeViolations(page)).toEqual([]);
  await page.getByRole("button", { name: "Passer cette étape" }).press("Enter");
  await page.getByRole("button", { name: "Terminer" }).press("Enter");
  await expect(title(page)).toHaveText("Aperçu");
});

test("the sidebar is hidden, comes back over the screen from the left edge, and is pinned", async ({ page }) => {
  await page.clock.install();
  await open(page, "#/overview");
  const menu = page.locator("nav#sidebar");
  const main = page.getByRole("main");
  await menu.getByRole("button", { name: "Masquer le menu" }).click();
  await expect(menu).toBeHidden();
  const alone = (await main.boundingBox())!.x;
  const size = page.viewportSize()!;

  await restAt(page, 2, size.height / 2, 200);
  await expect(menu).toBeHidden();
  await restAt(page, size.width / 2, size.height / 2, 500);
  await expect(menu).toBeHidden();
  await restAt(page, 2, size.height / 2, 260);
  await expect(menu).toBeVisible();
  expect((await main.boundingBox())!.x).toBe(alone);
  await restAt(page, size.width / 2, size.height / 2, 400);
  await expect(menu).toBeHidden();

  await restAt(page, 2, size.height / 2, 260);
  await menu.getByRole("button", { name: "Garder le menu affiché" }).click();
  await restAt(page, size.width / 2, size.height / 2, 1000);
  await expect(menu).toBeVisible();
  expect((await main.boundingBox())!.x).toBeGreaterThan(alone);
});

test("a hidden sidebar is out of reach of the keyboard, stays hidden, and Ctrl B or its button shows it", async ({ page }) => {
  await open(page, "#/overview");
  const menu = page.locator("nav#sidebar");
  await menu.getByRole("button", { name: "Masquer le menu" }).press("Enter");
  const show = page.getByRole("button", { name: "Afficher le menu" });
  await expect(show).toBeFocused();
  await expect(menu).toBeHidden();
  expect(await axeViolations(page)).toEqual([]);
  await page.reload();
  await expect(title(page)).toBeVisible();
  await expect(menu).toBeHidden();
  await show.press("Enter");
  await expect(menu.getByRole("button", { name: "Masquer le menu" })).toBeFocused();
  await page.keyboard.press("Control+b");
  await expect(menu).toBeHidden();
  await page.keyboard.press("Control+b");
  await expect(menu).toBeVisible();
});

test("the neons light once the sidebar has arrived, and stay still for who asks for less motion", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await open(page, "#/overview");
  const menu = page.locator("nav#sidebar");
  await page.keyboard.press("Control+b");
  await expect(menu).toBeHidden();
  await page.keyboard.press("Control+b");
  await expect.poll(() => animationsOf(menu)).toContain("ignite");
  await page.emulateMedia({ reducedMotion: "reduce" });
  await expect.poll(() => animationsOf(menu)).toEqual([]);
});

test("a sidebar come from the edge and gone again leaves the focus on what shows it", async ({ page }) => {
  await open(page, "#/overview");
  await page.keyboard.press("Control+b");
  const menu = page.locator("nav#sidebar");
  const show = page.getByRole("button", { name: "Afficher le menu" });
  const size = page.viewportSize()!;
  const come = async () => {
    // Gone first: a menu still sliding out would take the pointer instead of the edge.
    await expect(menu).toBeHidden();
    await page.mouse.move(2, size.height / 2);
    await expect(menu).toBeVisible();
    // At rest first: the pointer must not find itself outside a menu that is still sliding in.
    await expect.poll(async () => (await menu.boundingBox())?.x).toBe(0);
    await page.mouse.move(40, size.height / 2);
  };
  await come();
  await menu.getByRole("button", { name: "Actualiser" }).click();
  await page.keyboard.press("Escape");
  await expect(show).toBeFocused();
  await page.mouse.move(size.width / 2, size.height / 2);
  await come();
  await menu.getByRole("button", { name: "Actualiser" }).click();
  await page.mouse.move(size.width / 2, size.height / 2);
  await expect(menu).toBeHidden();
  await expect(show).toBeFocused();
});

test("a peeked sidebar kept by the palette leaves once it closes, unless the pointer is back", async ({ page }) => {
  await open(page, "#/overview");
  await page.keyboard.press("Control+b");
  const menu = page.locator("nav#sidebar");
  const search = menu.getByRole("button", { name: /^Chercher ou agir/ });
  const palette = page.getByRole("dialog");
  const size = page.viewportSize()!;
  const openFromEdge = async () => {
    await expect(menu).toBeHidden();
    await page.mouse.move(2, size.height / 2);
    await expect(menu).toBeVisible();
    await expect.poll(async () => (await menu.boundingBox())?.x).toBe(0);
    await search.click();
    await expect(palette).toBeVisible();
    await page.mouse.move(size.width - 20, size.height - 20);
  };
  await openFromEdge();
  await page.keyboard.press("Escape");
  await expect(menu).toBeHidden();
  await expect(page.getByRole("button", { name: "Afficher le menu" })).toBeFocused();

  await openFromEdge();
  await page.mouse.move(40, size.height / 2);
  await page.keyboard.press("Escape");
  await expect(palette).toBeHidden();
  await page.mouse.move(41, size.height / 2);
  await page.waitForTimeout(600);
  await expect(menu).toBeVisible();
});

/** What a press lands on in the empty room of the bar of the window. */
const gripped = (page: Page) =>
  page.evaluate(() => {
    const found = document.elementFromPoint(window.innerWidth / 2, 20);
    return Boolean(found?.closest("[data-tauri-drag-region]"));
  });

test("the window is still dragged under the palette and a form, which stay open", async ({ page }) => {
  await open(page, "#/overview");
  const dialog = page.getByRole("dialog");
  const size = page.viewportSize()!;
  await page.keyboard.press("Control+k");
  await expect(dialog).toBeVisible();
  expect(await gripped(page)).toBe(true);
  await page.mouse.click(size.width / 2, 20);
  await expect(dialog).toBeVisible();
  await page.keyboard.press("Escape");

  await open(page, "#/tasks/new");
  await expect(dialog).toBeVisible();
  expect(await gripped(page)).toBe(true);
  await page.mouse.click(size.width / 2, 20);
  await expect(dialog).toBeVisible();
});

// What is left of a window of 1280×800, then of the smallest one, at 200 %.
for (const [width, height] of [[640, 400], [400, 300]] as const) {
  test(`the bar of the window stays at the top of ${width}×${height}, over the menu`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    const controls = page.locator(".window-controls");
    /** In the corner, on the first line, and the one that a press reaches. */
    const inCorner = async () => {
      const box = (await controls.boundingBox())!;
      expect(box.y).toBeGreaterThanOrEqual(0);
      expect(box.y + box.height).toBeLessThanOrEqual(44);
      expect(await page.evaluate(() => document.documentElement.clientWidth) - box.x - box.width).toBeLessThanOrEqual(12);
      for (const button of await controls.locator("button").all()) await button.click({ trial: true });
      expect(await gripped(page)).toBe(true);
    };
    // A screen of the menu, then one with the way back, which takes a line of its own.
    for (const hash of ["#/overview", "#/approvals"]) {
      await open(page, hash);
      await inCorner();
      const menu = (await page.locator("#sidebar").boundingBox())!;
      expect(menu.y).toBeGreaterThanOrEqual(43);
      await page.evaluate(() => window.scrollTo(0, 10_000));
      await expect.poll(() => page.evaluate(() => window.scrollY)).toBeGreaterThan(0);
      await inCorner();
    }

    // The dialog starts under the bar, with the page at its top and scrolled.
    await open(page, "#/tasks/new");
    const dialog = page.getByRole("dialog");
    await expect(dialog).toBeVisible();
    await inCorner();
    expect((await dialog.boundingBox())!.y).toBeGreaterThanOrEqual(43);
    expect(await axeViolations(page)).toEqual([]);
    await page.mouse.click(width / 2, 20);
    await expect(dialog).toBeVisible();

    // What a dialog hides of the bar takes the focus back.
    await open(page, "#/overview");
    await page.locator("#help-button").focus();
    await page.keyboard.press("Control+k");
    await expect(dialog).toBeVisible();
    await inCorner();
    await page.keyboard.press("Escape");
    await expect(page.locator("#help-button")).toBeFocused();

    await open(page, "#/link-github");
    await page.getByRole("button", { name: "Reprendre la configuration" }).press("Enter");
    await expect(page.locator(".guided")).toBeVisible();
    await inCorner();
    const bar = (await page.locator(".topbar").boundingBox())!;
    expect((await page.locator(".guided").boundingBox())!.y).toBeGreaterThanOrEqual(bar.y + bar.height - 1);

    await open(page, "#/welcome");
    await inCorner();
  });
}

test("the guided steps leave of the bar what drags and closes the window", async ({ page }) => {
  await open(page, "#/link-github");
  await page.getByRole("button", { name: "Reprendre la configuration" }).press("Enter");
  await expect(page.locator(".guided")).toBeVisible();
  expect(await gripped(page)).toBe(true);
  await expect(page.locator("#help-button")).toBeHidden();
  await expect(page.locator(".sidebar-bar button").first()).toBeHidden();
  await expect(page.locator(".window-controls button")).toHaveCount(3);
  for (const button of await page.locator(".window-controls button").all()) await expect(button).toBeVisible();
});
