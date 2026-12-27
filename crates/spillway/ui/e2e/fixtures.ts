import { expect, test as base, type Locator, type Page } from "@playwright/test";
import { createRequire } from "node:module";

export { expect };

const axeScript = createRequire(import.meta.url).resolve("axe-core/axe.min.js");

/**
 * Every test also fails on an error of the page, a browser dialog, or a request that leaves the
 * server of the view: it loads nothing from elsewhere.
 */
export const test = base.extend<{ guard: void }>({
  guard: [
    async ({ page, baseURL }, use) => {
      const problems: string[] = [];
      page.on("pageerror", (error) => problems.push(`error: ${error.message}`));
      page.on("console", (message) => {
        if (["error", "warning"].includes(message.type())) problems.push(`console: ${message.text()}`);
      });
      page.on("dialog", (dialog) => {
        problems.push(`dialog: ${dialog.message()}`);
        void dialog.dismiss();
      });
      await page.context().route(
        (url) => url.origin !== new URL(baseURL!).origin,
        (route) => {
          problems.push(`request: ${route.request().url()}`);
          return route.abort();
        },
      );
      await use();
      expect(problems).toEqual([]);
    },
    { auto: true },
  ],
});

export const title = (page: Page) => page.getByRole("heading", { level: 1 });

/** Once what the screen reads has arrived. */
export async function loaded(page: Page): Promise<void> {
  await expect(title(page)).toBeVisible();
  await expect(page.getByText("Chargement…")).toHaveCount(0);
  await expect(page.getByText("Vérification du lien…")).toHaveCount(0);
  await expect(page.locator(".tile-value", { hasText: "…" })).toHaveCount(0);
}

export async function open(page: Page, hash: string): Promise<void> {
  await page.goto(`/${hash}`);
  await loaded(page);
}

/** Every axe rule, contrast included: here the page is rendered. */
export async function axeViolations(page: Page): Promise<string[]> {
  await page.addScriptTag({ path: axeScript });
  return page.evaluate(async () => {
    // Half faded in, a text has not its contrast yet. One that is cancelled is over too.
    const finite = document.getAnimations().filter((a) => Number.isFinite(a.effect?.getComputedTiming().endTime));
    await Promise.allSettled(finite.map((a) => a.finished));
    const axe = (window as unknown as { axe: typeof import("axe-core") }).axe;
    const result = await axe.run(document);
    return result.violations.map((v) => `${v.id}: ${v.help} (${v.nodes.map((n) => n.target.join(" ")).join(", ")})`);
  });
}

/**
 * Holds a deletion's button with the pointer until its question is there. A fixed time is not enough:
 * on a busy machine, the release can be handled before the end of the press.
 */
export async function holdWithPointer(page: Page, button: Locator): Promise<void> {
  await button.hover();
  await page.mouse.down();
  await expect(page.getByRole("alertdialog")).toBeVisible();
  await page.mouse.up();
}

/** Drags from the middle of `handle` by `dx` and `dy` pixels, in steps, as a hand does. */
export async function dragBy(page: Page, handle: Locator, dx: number, dy = 0): Promise<void> {
  const box = await handle.boundingBox();
  if (!box) throw new Error("nothing to drag: the handle is not on the screen");
  const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + dx, y + dy, { steps: 8 });
  await page.mouse.up();
}

const stopped = new WeakSet<Page>();

/**
 * Leaves the pointer at a point of the window while `ms` pass on the clock of the page, so that a
 * delay is tested to the millisecond without waiting for it. `page.clock.install()` comes first,
 * before the page opens. The first call stops the clock, which would otherwise also follow the real
 * time: from then on, only `page.clock` moves it.
 */
export async function restAt(page: Page, x: number, y: number, ms: number): Promise<void> {
  if (!stopped.has(page)) {
    // A moment ahead: the clock cannot be paused in its past, and it is still running until here.
    await page.clock.pauseAt((await page.evaluate(() => Date.now())) + 1000);
    stopped.add(page);
  }
  await page.mouse.move(x, y);
  await page.clock.runFor(ms);
}

/** The CSS animations running in `target` and what it holds, by name. */
export function animationsOf(target: Locator): Promise<string[]> {
  return target.evaluate((e) =>
    e
      .getAnimations({ subtree: true })
      .flatMap((a) => (a instanceof CSSAnimation && a.playState === "running" ? [a.animationName] : [])),
  );
}

/** Opens a drop-down and clicks the option of that name. */
export async function choose(page: Page, field: Locator, name: string | RegExp): Promise<void> {
  await field.click();
  await page.getByRole("option", { name, exact: true }).click();
}

/** From a linked app, the account: the two steps left. The page is then never loaded again: the
 * fake client lives as long as it. */
export async function linkGithub(page: Page): Promise<void> {
  await open(page, "#/link-github");
  await page.getByRole("button", { name: "Reprendre la configuration" }).press("Enter");
  await page.getByRole("button", { name: "Copier le code et ouvrir GitHub" }).press("Enter");
  for (const name of ["Continuer", "Continuer", "Terminer"]) await page.getByRole("button", { name }).press("Enter");
  await expect(page.getByText("Compte lié : octo-example")).toBeVisible();
}
