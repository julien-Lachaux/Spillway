import type { Page } from "@playwright/test";

import { axeViolations, expect, open, test } from "./fixtures";
import { dialogs, screens } from "./screens";

/** Set to write a screenshot of every screen there. */
const shots = process.env.E2E_SHOTS;

/** The first is wide, the second leaves the content little room, the third is 1280×800 at 200 %. */
const windows = [
  ["wide", 1440, 900],
  ["split", 900, 800],
  ["zoomed", 640, 400],
] as const;

/** The screens with a grid, or whose blocks a narrow content squeezes. */
const shown = screens.filter(([name]) =>
  /^(overview|environment-|project$|group$|workspace|task-|orchestrator|rules|configuration|docs)/.test(name) &&
  !dialogs.includes(name),
);

/** The texts of the content area that stick out of their block, and the blocks that scroll sideways. */
function overflows(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const main = document.querySelector("main")!;
    const out: string[] = [];
    // These scroll or cut on their own, on purpose.
    const apart = ".scroll, .log, .visually-hidden, .select-field, .select-popup, .row-menu-items, .toasts";
    const blocks = ".card, .tile, .banner, .todo li, main";
    const walker = document.createTreeWalker(main, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const element = node.parentElement!;
      if (!node.textContent!.trim() || element.closest(apart)) continue;
      const block = element.closest(blocks)!.getBoundingClientRect();
      const range = document.createRange();
      range.selectNodeContents(node);
      for (const box of range.getClientRects()) {
        if (box.width && (box.right > block.right + 1 || box.left < block.left - 1)) {
          out.push(node.textContent!.trim());
        }
      }
    }
    for (const block of [document.documentElement, main, ...main.querySelectorAll<HTMLElement>(".card, .tile, .banner")]) {
      if (block.scrollWidth > block.clientWidth) out.push(`${block.tagName}.${block.className} scrolls sideways`);
    }
    return out;
  });
}

// One test per screen: a single one over all of them fills its time limit in WebKit.
for (const [size, width, height] of windows) {
  for (const [name, hash] of shown) {
    test(`no text leaves its block: ${name}, ${size} window`, async ({ page }, info) => {
      await page.setViewportSize({ width, height });
      await open(page, hash);
      expect(await overflows(page), name).toEqual([]);
      expect(await axeViolations(page), name).toEqual([]);
      if (shots) await page.screenshot({ path: `${shots}/${info.project.name}/${size}-${name}.png`, fullPage: true });
    });
  }
}

const columns = (page: Page, grid: string) =>
  page.locator(grid).first().evaluate((element) => getComputedStyle(element).gridTemplateColumns.split(" ").filter((track) => track !== "0px").length);

test("grids follow the width of the content, not of the window", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  // As a panel beside the content would: the window keeps its width.
  const narrow = () => page.locator(".column").evaluate((element) => (element.style.maxWidth = "520px"));

  await open(page, "#/overview");
  expect(await columns(page, ".kpis")).toBe(4);
  await narrow();
  expect(await columns(page, ".kpis")).toBe(2);
  expect(await columns(page, ".cards")).toBe(1);
  expect(await overflows(page)).toEqual([]);

  await open(page, "#/environments/dev-server-1");
  await narrow();
  expect(await columns(page, ".detail-cards")).toBe(1);
  expect(await overflows(page)).toEqual([]);

  await open(page, "#/tasks/local%2Ft-3");
  await narrow();
  expect(await columns(page, ".columns")).toBe(1);
  expect(await overflows(page)).toEqual([]);
});

test("a long review stays in a block as wide as its card", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await open(page, "#/tasks/local%2Ft-2");
  const card = page.locator("section", { has: page.locator("#task-review") });
  const [outer, inner] = [(await card.boundingBox())!, (await card.locator("pre").boundingBox())!];
  expect(inner.width).toBeGreaterThan(outer.width * 0.9);
  expect(outer.height).toBeLessThan(600);
});

test("the actions of an environment are in sight in a small window", async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 });
  await open(page, "#/environments");
  const table = page.getByRole("region", { name: "Environnements" });
  expect(await table.evaluate((frame) => frame.scrollWidth - frame.clientWidth)).toBe(0);
  // The cells go with their header.
  const shown = async () => [
    await table.locator("thead th:visible").count(),
    await table.locator("tbody tr").first().locator(":is(th, td):visible").count(),
  ];
  const spare = ["Accès", "Compatibilité"].map((name) => table.getByRole("columnheader", { name, includeHidden: true }));
  for (const column of spare) await expect(column).toBeHidden();
  expect(await shown()).toEqual([7, 7]);
  expect(await axeViolations(page)).toEqual([]);

  await page.setViewportSize({ width: 1280, height: 800 });
  for (const column of spare) await expect(column).toBeVisible();
  expect(await shown()).toEqual([9, 9]);
});

// A size container must not become the frame of what floats inside it.
test("the menu of a row stays beside its button", async ({ page }) => {
  await open(page, "#/projects/demo-site");
  const menu = page.locator(".row-menu").first();
  await menu.locator("summary").click();
  const button = (await menu.locator("summary").boundingBox())!;
  const items = (await menu.locator(".row-menu-items").boundingBox())!;
  expect(Math.abs(items.x + items.width - (button.x + button.width))).toBeLessThanOrEqual(1);
  const gap = items.y > button.y ? items.y - button.y - button.height : button.y - items.y - items.height;
  expect(Math.abs(gap - 4)).toBeLessThanOrEqual(1);
});

// Those of Windows take 15 px of the sidebar and of a dialog; these browsers hide theirs.
test("what scrolls has a thin scrollbar", async ({ page }) => {
  await open(page, "#/overview");
  for (const scroller of ["#sidebar", "main"]) {
    await expect(page.locator(scroller)).toHaveCSS("scrollbar-width", "thin");
  }
});
