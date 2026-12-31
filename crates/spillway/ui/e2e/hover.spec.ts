import type { Locator, Page } from "@playwright/test";

import { axeViolations, expect, open, test } from "./fixtures";
import { dialogs, screens } from "./screens";

/** Colours of src/tokens.css: the pink that is read, the one that is drawn, the text. */
const PINK = "rgb(244, 114, 182)";
const BRAND = "rgb(227, 25, 126)";
/** The brand pink laid over what is behind. */
const tint = (share: number) => new RegExp(`[/,] ${share}\\)$`);
const TEXT = "rgb(217, 223, 232)";
const NEON = "rgb(255, 208, 232)";
const GREEN = "rgb(25, 227, 145)";
const AMBER = "rgb(227, 160, 25)";
const BLUE = "rgb(46, 138, 242)";
const RED = "rgb(242, 81, 49)";
const CLEAR = "rgba(0, 0, 0, 0)";
/** The widest layer of the halo of a framed control. */
const HALO = /0px 0px 20px/;

// The end state is read, not the way to it.
test.use({ contextOptions: { reducedMotion: "reduce" } });

/** Focus as the keyboard gives it: the pointer is taken away, so that hover does not answer. */
async function focusByKeyboard(page: Page, target: Locator): Promise<void> {
  await page.mouse.move(0, 0);
  // Asked for outright: after a click, WebKit does not take a script's focus for the keyboard's.
  await target.evaluate((e) => (e as HTMLElement).focus({ focusVisible: true } as FocusOptions));
}

const states: [string, (page: Page, target: Locator) => Promise<void>][] = [
  ["hovered", (_page, target) => target.hover()],
  ["focused", focusByKeyboard],
];

for (const [state, reach] of states) {
  test(`a framed control ${state} has a pink outline and glow`, async ({ page }) => {
    for (const [hash, name] of [
      ["#/configuration/alerts", "button:Enregistrer les seuils"],
      ["#/environments", "link:Ajouter un environnement"],
    ] as const) {
      await open(page, hash);
      const [role, label] = name.split(":") as ["button" | "link", string];
      const target = page.getByRole("main").getByRole(role, { name: label, exact: true });
      await reach(page, target);
      await expect(target).toHaveCSS("box-shadow", HALO);
      await expect(target).toHaveCSS("border-top-color", BRAND);
    }
  });

  test(`a link ${state} is underlined, without a frame`, async ({ page }) => {
    await open(page, "#/projects");
    const link = page.getByRole("main").getByRole("link", { name: "demo-api", exact: true });
    await expect(link).toHaveCSS("background-size", "0px 2px");
    await reach(page, link);
    await expect(link).toHaveCSS("background-size", "100% 2px");
    await expect(link).toHaveCSS("box-shadow", "none");
  });

  test(`text buttons and tabs ${state} turn pink, without a frame`, async ({ page }) => {
    await open(page, "#/environments/local");
    // Named: focus selects a tab, so "the first one not selected" would then be another.
    const tab = page.getByRole("tab", { name: "Répertoires" });
    await reach(page, tab);
    await expect(tab).toHaveCSS("color", PINK);
    await expect(tab).toHaveCSS("box-shadow", "none");

    const help = page.locator("#help-button");
    await reach(page, help);
    await expect(help).toHaveCSS("color", PINK);
    await expect(help).toHaveCSS("box-shadow", "none");
    await expect(help).toHaveCSS("border-top-color", CLEAR);
    await expect(help).toHaveCSS("background-color", CLEAR);
  });

  test(`a navigation entry ${state} shows its rail, without a halo`, async ({ page }) => {
    await open(page, "#/overview");
    const nav = page.getByRole("navigation", { name: "Sections" });
    for (const entry of [nav.getByRole("link", { name: "Projets" })]) {
      await reach(page, entry);
      await expect(entry).toHaveCSS("color", TEXT);
      await expect(entry).toHaveCSS("box-shadow", "none");
      await expect(entry).toHaveCSS("background-image", /linear-gradient/);
      const rail = () => entry.evaluate((e) => getComputedStyle(e, "::before").backgroundColor);
      await expect.poll(rail).not.toBe(CLEAR);
    }
  });

  test(`the search of the menu ${state} lights up like the current entry, without its tube`, async ({ page }) => {
    await open(page, "#/overview");
    const search = page.getByRole("navigation", { name: "Sections" }).getByRole("button", { name: /^Chercher ou agir/ });
    await reach(page, search);
    await expect(search).toHaveCSS("color", PINK);
    await expect(search).toHaveCSS("box-shadow", "none");
    await expect(search).toHaveCSS("background-image", "none");
    await expect(search.locator(".icon")).toHaveCSS("color", NEON);
    await expect.poll(() => search.evaluate((e) => getComputedStyle(e, "::before").backgroundColor)).toBe(CLEAR);
  });

  test(`a tile ${state} is framed as a whole`, async ({ page }) => {
    await open(page, "#/overview");
    const link = page.locator(".tile a").first();
    const tile = page.locator(".tile").filter({ has: page.locator("a") }).first();
    await reach(page, link);
    await expect(tile).toHaveCSS("box-shadow", HALO);
    await expect(tile).toHaveCSS("border-top-color", BRAND);
    await expect(link).toHaveCSS("background-image", "none");
  });
}

test("a primary button is tinted and glows before it is reached", async ({ page }) => {
  await open(page, "#/overview");
  const primary = page.getByRole("link", { name: "Nouvelle tâche" });
  await expect(primary).toHaveCSS("background-color", tint(0.16));
  await expect(primary).toHaveCSS("color", PINK);
  await expect(primary).toHaveCSS("border-top-color", BRAND);
  await expect(primary).toHaveCSS("box-shadow", /0px 0px 6px/);
  await primary.hover();
  await expect(primary).toHaveCSS("background-color", tint(0.26));
  await expect(primary).toHaveCSS("box-shadow", HALO);
});

for (const [state, reach] of states) {
  test(`a deletion ${state} glows red, not pink`, async ({ page }) => {
    await open(page, "#/workspaces/local%2Fdemo-site-fix-login");
    const danger = page.locator("main button.danger").first();
    await reach(page, danger);
    await expect(danger).toHaveCSS("border-top-color", RED);
    await expect(danger).toHaveCSS("box-shadow", HALO);
    const red = await danger.evaluate((e) => getComputedStyle(e).boxShadow);
    expect(red).toMatch(/0\.949\d* 0\.317\d* 0\.192\d*|242, 81, 49/);
  });

  test(`a picture alone ${state} lights up in its own colour, without a frame`, async ({ page }) => {
    await open(page, "#/environments/local");
    await page.getByRole("button", { name: "Vérifier la connexion" }).press("Enter");
    const close = page.locator(".toast").getByRole("button", { name: "Fermer" });
    for (const [picture, colour] of [
      [page.getByRole("button", { name: /^Notifications/ }), NEON],
      [close, GREEN],
    ] as const) {
      await reach(page, picture);
      await expect(picture).toHaveCSS("box-shadow", "none");
      await expect(picture).toHaveCSS("border-top-width", "0px");
      await expect(picture).toHaveCSS("background-color", CLEAR);
      await expect(picture.locator(".icon")).toHaveCSS("color", colour);
      await expect(picture.locator(".icon")).toHaveCSS("filter", /drop-shadow/);
    }
    await page.getByRole("button", { name: "Aide de cet écran", exact: true }).click();
    const shut = page.getByRole("complementary", { name: "Aide de cet écran" }).locator("header .picture");
    await reach(page, shut);
    await expect(shut).toHaveCSS("box-shadow", "none");
    await expect(shut.locator(".icon")).toHaveCSS("color", NEON);
  });
}

test("the bell has no frame, and hovering it lights nothing more", async ({ page }) => {
  await open(page, "#/overview");
  const bell = page.getByRole("banner").getByRole("button", { name: /^Notifications/ });
  // Unread: the picture is lit before it is reached.
  await expect(bell.locator(".icon")).toHaveCSS("filter", /drop-shadow/);
  await bell.hover();
  await expect(bell).toHaveCSS("box-shadow", "none");
  await expect(bell).toHaveCSS("border-top-width", "0px");
});

test("a warning and an error are drawn, each with its own shape, forced colours included", async ({ page, request }) => {
  await open(page, "#/environments");
  const drawn = (selector: string, pseudo?: string) =>
    page
      .locator(selector)
      .first()
      .evaluate((e, p) => {
        const { maskImage, backgroundColor, width } = getComputedStyle(e, p);
        return { picture: maskImage.slice(5, -2), backgroundColor, width };
      }, pseudo);
  const warning = await drawn('.badge[data-status="incompatible"]', "::before");
  const danger = await drawn('.badge[data-status="stale"]', "::before");
  expect([warning.width, danger.width]).toEqual(["14px", "14px"]);
  expect([warning.backgroundColor, danger.backgroundColor]).toEqual([AMBER, RED]);
  expect(warning.picture).not.toBe(danger.picture);
  for (const { picture } of [warning, danger]) expect((await request.get(picture)).headers()["content-type"]).toContain("svg");

  await open(page, "#/notifications");
  expect((await drawn('.glyph[data-level="danger"]')).picture).toBe(danger.picture);
  expect((await drawn('.glyph[data-level="warning"]')).picture).toBe(warning.picture);

  // A background loses its colour there, and the sign would go with it.
  await page.emulateMedia({ forcedColors: "active" });
  const [sign, ground] = await page.locator('.glyph[data-level="danger"]').first().evaluate((e) => [getComputedStyle(e).backgroundColor, getComputedStyle(document.body).backgroundColor]);
  expect(sign).not.toBe(ground);
});

test("what waits has the colour of what it asks for, and never the green of what is done", async ({ page }) => {
  const tones = { failure: RED, grant: AMBER, review: BLUE, command: PINK };
  const colours = (selector: string) => page.locator(selector).evaluateAll((all) => all.map((e) => getComputedStyle(e).backgroundColor));
  await open(page, "#/overview");
  for (const [tone, colour] of Object.entries(tones)) {
    expect([...new Set(await colours(`.rail[data-tone="${tone}"]`))]).toEqual([colour]);
  }
  expect(await axeViolations(page)).toEqual([]);

  // In the bell, then on the page, where what has ended keeps its colour.
  await page.getByRole("banner").getByRole("button", { name: /non lue/ }).click();
  await expect(page.locator(".issues.compact .glyph[data-tone]").first()).toBeVisible();
  expect(await colours(".issues.compact .glyph[data-tone]")).not.toContain(GREEN);
  expect(await axeViolations(page)).toEqual([]);
  await open(page, "#/notifications");
  for (const [tone, colour] of Object.entries(tones)) {
    expect([...new Set(await colours(`.glyph[data-tone="${tone}"]`))]).toEqual([colour]);
  }
  await page.getByRole("button", { name: /^Toutes/ }).click();
  await expect(page.locator('.glyph[data-level="ok"]:not([data-tone])').first()).toHaveCSS("color", GREEN);
  expect(await axeViolations(page)).toEqual([]);
});

test("a row under the pointer is tinted", async ({ page }) => {
  await open(page, "#/projects");
  const cell = page.getByRole("main").locator("tbody td").first();
  await expect(cell).toHaveCSS("background-color", CLEAR);
  await cell.hover();
  await expect(cell).not.toHaveCSS("background-color", CLEAR);
});

test("an item of a row's menu is tinted and glows, without a border", async ({ page }) => {
  await open(page, "#/projects/demo-site");
  await page.locator(".row-menu summary").first().click();
  const item = page.locator(".row-menu[open] .row-menu-items a").first();
  await item.hover();
  await expect(item).toHaveCSS("box-shadow", HALO);
  await expect(item).toHaveCSS("background-color", "rgb(34, 43, 56)");
  await expect(item).toHaveCSS("border-top-width", "0px");
});

test("a control that offers nothing does not light up", async ({ page }) => {
  await open(page, "#/environments/local");
  const off = page.locator('main button[aria-disabled="true"]').first();
  await off.hover();
  await expect(off).toHaveCSS("box-shadow", "none");
  await expect(off).toHaveCSS("cursor", "not-allowed");
});

test("nothing moves for who asked for less movement", async ({ page }) => {
  await open(page, "#/projects");
  for (const target of ["main a.btn", ".sidebar a", ".topbar .bell"]) {
    await expect(page.locator(target).first()).toHaveCSS("transition-duration", "0s");
  }
});

test("forced colours get the system's outline", async ({ page, browserName }) => {
  test.skip(browserName !== "chromium", "emulated by Chromium only");
  await page.emulateMedia({ forcedColors: "active" });
  await open(page, "#/projects");
  for (const target of ["main a.btn", ".sidebar a >> nth=1", "main td a", ".topbar .bell"]) {
    const control = page.locator(target).first();
    await control.hover();
    await expect(control, target).toHaveCSS("outline-style", "solid");
  }
});

/** What the pointer changes on a control: nothing when the answer is the one of its kind. */
function missing(element: Element): string | null {
  const style = getComputedStyle(element);
  const [pink, brand, red] = ["rgb(244, 114, 182)", "rgb(227, 25, 126)", "rgb(242, 81, 49)"];
  const halo = (of: CSSStyleDeclaration) => of.boxShadow.includes("0px 0px 20px");
  if (element.matches(".sidebar .search")) {
    return style.color === pink && style.boxShadow === "none" ? null : "not pink, or framed";
  }
  if (element.matches(".sidebar a")) {
    return style.backgroundImage.includes("gradient") ? null : "no rail";
  }
  if (element.matches(".picture")) {
    const lit = getComputedStyle(element.querySelector(".icon")!).filter.includes("drop-shadow");
    return lit && style.boxShadow === "none" && style.borderTopWidth === "0px" ? null : "not lit, or framed";
  }
  if (element.matches(".tile a")) {
    return halo(getComputedStyle(element.closest(".tile")!)) ? null : "tile without halo";
  }
  if (element.matches('[role="tab"], .tabs button, button.ghost, summary.ghost, a.btn.ghost')) {
    return style.color === pink && style.boxShadow === "none" ? null : "not pink, or framed";
  }
  if (element.matches(".sub-nav a")) {
    return style.color === pink && style.boxShadow === "none" ? null : "not pink, or framed";
  }
  if (element.matches("a:not(.btn, .row-menu-items a)")) {
    const lined = element.matches(".inline") ? style.textDecorationLine.includes("underline") : style.backgroundSize === "100% 2px";
    return lined && style.boxShadow === "none" ? null : "not underlined, or framed";
  }
  return halo(style) && style.borderTopColor === (element.matches(".danger") ? red : brand) ? null : "no halo";
}

// One test per screen: a single one over all of them fills its time limit in WebKit.
for (const [name, hash] of screens) {
  test(`every clickable answers the pointer as its kind does: ${name}`, async ({ page }) => {
    const wrong: string[] = [];
    await open(page, hash);
    // Under a dialog, nothing else answers.
    const root = dialogs.includes(name) ? page.getByRole("dialog") : page.locator("body");
    const clickables = root.locator(
      "a[href]:not(.skip), button:not([aria-disabled=true], :disabled), summary, [role=tab]",
    );
    for (const control of await clickables.all()) {
      if (!(await control.isVisible())) continue;
      await control.hover();
      const problem = await control.evaluate(missing);
      if (problem) wrong.push(`${name}: ${problem}: ${await control.evaluate((e) => e.outerHTML.slice(0, 120))}`);
    }
    expect(wrong).toEqual([]);
  });
}

test("hovered controls keep their contrast", async ({ page }) => {
  for (const [hash, target] of [
    ["#/overview", "main a.btn.primary"],
    ["#/workspaces/local%2Fdemo-site-fix-login", "main button.danger"],
    ["#/environments/local", '[role="tab"][aria-selected="false"]'],
    ["#/overview", ".sidebar a >> nth=2"],
    ["#/overview", ".sidebar a[aria-current=page]"],
  ] as const) {
    await open(page, hash);
    await page.locator(target).first().hover();
    expect(await axeViolations(page), `${hash} ${target}`).toEqual([]);
  }
});
