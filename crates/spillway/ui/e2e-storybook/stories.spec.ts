import { readFileSync } from "node:fs";

import { test as plain } from "@playwright/test";

import { axeViolations, expect, test } from "../e2e/fixtures";

interface Entry {
  id: string;
  title: string;
  name: string;
  type: "story" | "docs";
}

const { entries } = JSON.parse(readFileSync("storybook-static/index.json", "utf8")) as {
  entries: Record<string, Entry>;
};
const all = Object.values(entries);

/** A story is a piece of a page: the landmarks and the title are the page's. */
const PAGE_RULES = /^(region|landmark-one-main|page-has-heading-one):/;

for (const { id, title, name } of all.filter(({ type }) => type === "story")) {
  test(`${title}, ${name}: accessible, and as it was`, async ({ page }) => {
    // The accessibility panel of Storybook must not run axe at the same time as this test.
    await page.goto(`/iframe.html?id=${id}&viewMode=story&globals=a11y.manual:!true`);
    // Storybook says when the story, and what it plays, is over.
    await expect(page.locator("body.sb-show-main")).toBeAttached();
    // A dialog leaves the root for the end of the body.
    await expect(page.locator("#storybook-root [lang] > *, [role=dialog], [role=alertdialog]").filter({ visible: true }).first()).toBeVisible();
    await page.evaluate(() => document.fonts.ready);
    const found = (await axeViolations(page)).filter((violation) => !PAGE_RULES.test(violation));
    expect(found).toEqual([]);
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
