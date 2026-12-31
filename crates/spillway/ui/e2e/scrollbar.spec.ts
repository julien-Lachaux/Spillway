import { expect, linkGithub, test } from "./fixtures";

// Playwright hides the scrollbars of Chromium: here they take their width, as in the window on Windows.
test.use({ launchOptions: { ignoreDefaultArgs: ["--hide-scrollbars"] } });

test("the main button of a dialog does not move when a scrollbar appears", async ({ page, browserName }) => {
  test.skip(browserName !== "chromium", "WebKit draws its scrollbars over the content");
  await linkGithub(page);
  await page.setViewportSize({ width: 800, height: 600 });
  await page.goto("/#/tasks/new");
  const dialog = page.locator(".dialog");
  const main = dialog.locator(".primary");
  await expect(main).toBeVisible();
  const measure = async (height: number) => {
    await page.setViewportSize({ width: 800, height });
    const [scrolls, bar] = await dialog.evaluate((one: HTMLElement) => [one.scrollHeight > one.clientHeight, one.offsetWidth - one.clientWidth - 2] as const);
    return { scrolls, bar, x: (await main.boundingBox())!.x };
  };
  const short = await measure(400);
  // The scrollbar does take some room, or this proves nothing.
  expect(short.bar).toBeGreaterThan(5);
  // The form has the steps before a task above it: high enough for both.
  const tall = await measure(2000);
  expect([short.scrolls, tall.scrolls]).toEqual([true, false]);
  expect(short.x).toBe(tall.x);
});
