import type { Page } from "@playwright/test";

import { expect, open, test, title } from "./fixtures";
import { screens } from "./screens";

/** The controls of the page in document order: what Tab is expected to reach. */
async function controls(page: Page): Promise<number> {
  return page.evaluate(() => {
    const found = [...document.querySelectorAll<HTMLElement>("a[href], button, summary, select, input, textarea, [tabindex='0']")]
      // A tab list is one stop, on its selected tab: the arrows move inside it.
      .filter((c) => c.getAttribute("role") !== "tab" && !c.closest("[hidden], details:not([open]) > :not(summary)"))
      .map((c) =>
        c.getAttribute("role") === "tablist" ? c.querySelector<HTMLElement>("[aria-selected='true']")! : c,
      );
    found.forEach((control, index) => (control.dataset.order = String(index)));
    return found.length;
  });
}

for (const [name, hash] of screens) {
  test(`${name}: Tab reaches every control, in order, with a visible focus`, async ({ page }) => {
    await open(page, hash);
    const count = await controls(page);
    for (let index = 0; index < count; index++) {
      await page.keyboard.press("Tab");
      const focused = await page.evaluate(() => {
        const element = document.activeElement as HTMLElement;
        const box = element.getBoundingClientRect();
        return {
          order: element.dataset.order,
          outline: getComputedStyle(element).outlineStyle !== "none",
          onScreen: box.right > 0 && box.bottom > 0 && box.left < window.innerWidth,
        };
      });
      expect(focused, `stop ${index}`).toEqual({ order: String(index), outline: true, onScreen: true });
    }
  });
}

test("the skip link jumps to the content", async ({ page }) => {
  await open(page, "#/overview");
  await page.keyboard.press("Tab");
  await expect(page.getByRole("link", { name: "Aller au contenu" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("main")).toBeFocused();
  await expect(title(page)).toHaveText("Aperçu");
});

test("the arrows move between the tabs of an environment", async ({ page }) => {
  await open(page, "#/environments/dev-server-1");
  const tab = (name: string) => page.getByRole("tab", { name });
  await tab("Ateliers").focus();
  await page.keyboard.press("ArrowRight");
  await expect(tab("Répertoires")).toBeFocused();
  await expect(tab("Répertoires")).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("ArrowRight");
  await expect(page.getByRole("tabpanel")).toContainText("pre-commit");
});
