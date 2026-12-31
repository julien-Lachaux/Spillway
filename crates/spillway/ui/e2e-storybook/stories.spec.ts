import { readFileSync } from "node:fs";

import { test as plain, type Page } from "@playwright/test";

import { axeViolations, expect, test } from "../e2e/fixtures";

interface Entry {
  id: string;
  title: string;
  name: string;
  type: "story" | "docs";
  tags?: string[];
}

const { entries } = JSON.parse(readFileSync("storybook-static/index.json", "utf8")) as {
  entries: Record<string, Entry>;
};
const all = Object.values(entries);

/** A story of a component is a piece of a page: the landmarks and the title are the page's. */
const PAGE_RULES = /^(region|landmark-one-main|page-has-heading-one):/;
/** axe lets the first link of a page skip to its content: here, Storybook's own hidden links come first. */
const SKIP_LINK = /^region:.*\(\.skip\)$/;
const isScreen = (title: string) => title.startsWith("Écrans/");

/** Where a story is: `finished` once it is drawn and what it plays is over. */
const phase = (page: Page) =>
  page.evaluate(() => {
    const preview = (window as unknown as { __STORYBOOK_PREVIEW__?: { storyRenders: { phase?: string }[] } })
      .__STORYBOOK_PREVIEW__;
    return preview?.storyRenders?.[0]?.phase ?? "none";
  });

async function show(page: Page, id: string): Promise<void> {
  // What says how long ago something was depends on this hour.
  await page.clock.setFixedTime(new Date("2026-12-23T08:05:00Z"));
  // The accessibility panel of Storybook must not run axe at the same time as this test.
  await page.goto(`/iframe.html?id=${id}&viewMode=story&globals=a11y.manual:!true`);
  await expect.poll(() => phase(page), { timeout: 30_000 }).toMatch(/^(finished|errored|aborted)$/);
  await expect(page.locator(".sb-errordisplay")).toBeHidden();
  expect(await phase(page)).toBe("finished");
  await expect(page.getByText("Chargement…")).toHaveCount(0);
  await page.evaluate(() => document.fonts.ready);
}

for (const { id, title, name, tags } of all.filter(({ type }) => type === "story")) {
  test(`${title}, ${name}: accessible, and as it was`, async ({ page }) => {
    // The tag `small-window` of a screen asks for the smallest one that is looked after, and
    // `zoomed-window` for what is left of 1280×800 at 200 %.
    const size = tags?.includes("small-window")
      ? { width: 800, height: 600 }
      : tags?.includes("zoomed-window")
        ? { width: 640, height: 400 }
        : { width: 1280, height: 800 };
    if (isScreen(title)) await page.setViewportSize(size);
    await show(page, id);
    const found = await axeViolations(page);
    expect(found.filter((violation) => !(isScreen(title) ? SKIP_LINK : PAGE_RULES).test(violation))).toEqual([]);
    // Chromium at times first draws a text that is between two pixels one pixel higher, and leaves
    // it there. Laid out again, the page is always drawn the same; the focus stays.
    await page.evaluate(() => {
      const { body } = document;
      body.style.zoom = "1.01";
      void body.offsetTop;
      body.style.zoom = "";
    });
    await expect(page).toHaveScreenshot(`${id}.png`, { fullPage: true, maxDiffPixels: 100 });
  });
}

// Storybook itself logs warnings of the browser: only what it shows counts here.
plain("Storybook opens on the brand guide, and says the version of a component", async ({ page }) => {
  await page.goto("/");
  await expect(
    page.frameLocator("#storybook-preview-iframe").getByRole("heading", { name: "Design system de Spillway" }),
  ).toBeVisible();
  await page.goto("/?path=/docs/composants-basiques-button--docs");
  await expect(page.locator('[data-item-id="composants-basiques-button"]')).toContainText(/Button \d+\.\d+\.\d+/);
});

for (const { id, title } of all.filter(({ type }) => type === "docs")) {
  test(`the page ${title} is shown`, async ({ page }) => {
    await page.goto(`/iframe.html?id=${id}&viewMode=docs`);
    // Not the heading that Storybook shows while the page comes.
    const heading = page.locator("#storybook-docs h1");
    await expect(heading).toBeVisible();
    // The language a screen reader takes.
    const language = () => heading.evaluate((h) => h.closest("[lang]")?.getAttribute("lang"));
    await expect.poll(language).toBe(title.startsWith("Charte graphique/") ? "fr" : "en");
    await expect(page.locator(".sb-errordisplay")).toBeHidden();
    if (process.env.E2E_SHOTS) {
      await page.screenshot({ path: `${process.env.E2E_SHOTS}/docs/${id}.png`, fullPage: true });
    }
  });
}
