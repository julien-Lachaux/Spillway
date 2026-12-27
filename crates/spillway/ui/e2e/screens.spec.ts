import { axeViolations, expect, open, test, title } from "./fixtures";
import { dialogs, screens } from "./screens";

/** Set to write a screenshot of every screen there. */
const shots = process.env.E2E_SHOTS;

for (const [name, hash, heading, content] of screens) {
  test(`${name} is shown and accessible`, async ({ page }, info) => {
    await open(page, hash);
    await expect(title(page)).toHaveText(heading);
    await expect(page).toHaveTitle(new RegExp(`${name.startsWith("docs") ? ".+ · " : "^"}${heading} · Spillway$`));
    const shown = page.getByRole(dialogs.includes(name) ? "dialog" : "main");
    await expect(shown.getByText(content).first()).toBeVisible();
    if (shots) await page.screenshot({ path: `${shots}/${info.project.name}/${name}.png`, fullPage: true });
    expect(await axeViolations(page)).toEqual([]);
  });
}

test("a narrow window does not scroll sideways", async ({ page }, info) => {
  await page.setViewportSize({ width: 360, height: 740 });
  for (const [name, hash] of screens) {
    await open(page, hash);
    // Wide tables scroll inside their own region, never the page.
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    expect(overflow, name).toBeLessThanOrEqual(0);
    // Nor the screen, which scrolls on its own.
    const within = await page.evaluate(() => {
      const main = document.querySelector("main")!;
      return main.scrollWidth - main.clientWidth;
    });
    expect(within, name).toBeLessThanOrEqual(0);
    if (shots) await page.screenshot({ path: `${shots}/${info.project.name}/narrow-${name}.png`, fullPage: true });
  }
});

test("shows what a container wrote as text only", async ({ page }) => {
  await open(page, "#/workspaces/local%2Fdemo-site-fix-login/logs");
  await expect(page.getByRole("log")).toContainText("<img src=x onerror=alert(1)> GET /");
  await expect(page.locator("main img")).toHaveCount(0);
});
