import type { Page } from "@playwright/test";

import { expect, linkGithub, open, test } from "./fixtures";

/** The third is 1280×800 at 200 %. */
const windows = [
  [1280, 800],
  [800, 600],
  [640, 400],
] as const;

const footers = ".dialog-actions, .step-bar";
const button = (page: Page, name: string | RegExp) => page.getByRole("button", { name });

/** The distance of the main button to the right and the bottom of its frame. */
function place(page: Page): Promise<{ inFooter: boolean; seen: boolean; right: number; bottom: number }> {
  return page.evaluate(() => {
    const frame = [...document.querySelectorAll(".dialog, .guided, .wizard")].pop()!;
    const [main, ...others] = [...frame.querySelectorAll(".primary")].reverse();
    const box = main!.getBoundingClientRect();
    const around = frame.getBoundingClientRect();
    return {
      inFooter: others.length === 0 && main!.closest(".dialog-actions, .step-bar") !== null,
      seen: box.bottom <= innerHeight && box.right <= innerWidth,
      right: Math.round(around.right - box.right),
      bottom: Math.round(Math.min(around.bottom, innerHeight) - box.bottom),
    };
  });
}

/** What the keyboard reaches and cannot be seen, whole or in part, because of the footer. */
async function hidden(page: Page): Promise<string[]> {
  const out: string[] = [];
  for (let press = 0; press < 25; press++) {
    await page.keyboard.press("Tab");
    const name = await page.evaluate(async (footers) => {
      const covered = (): string | null => {
        const at = document.activeElement;
        const footer = [...document.querySelectorAll(footers)].pop();
        if (!at || at === document.body || !footer || footer.contains(at)) return null;
        const box = at.getBoundingClientRect();
        const under = box.bottom > footer.getBoundingClientRect().top + 1 && box.top >= 0 && box.height < innerHeight / 3;
        return under || box.top >= innerHeight || box.bottom <= 0 ? (at.textContent!.trim() || at.id || at.tagName) : null;
      };
      // The browser may scroll to the focus a few frames after it moved: what stays covered counts.
      for (let frame = 0; frame < 30 && covered(); frame++) await new Promise(requestAnimationFrame);
      return covered();
    }, footers);
    if (name) out.push(name);
  }
  return out;
}

test("the main button of a dialog stays at the bottom right, in sight", async ({ page }) => {
  await linkGithub(page);
  for (const [width, height] of windows) {
    await page.setViewportSize({ width, height });
    for (const hash of ["#/new-group", "#/new-project", "#/tasks/new", "#/workspaces/new", "#/add-environment"]) {
      await page.goto(`/${hash}`);
      await expect(page.locator(".dialog .primary")).toBeVisible();
      expect(await place(page), `${hash} ${width}`).toEqual({ inFooter: true, seen: true, right: 19, bottom: 11 });
      expect(await hidden(page), `${hash} ${width}`).toEqual([]);
    }
  }
});

for (const [width, height] of windows) {
  test(`the main button of the guided steps does not move from one to the next, ${width}×${height}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await linkGithub(page);
    await page.goto("/#/new-project");
    await page.getByRole("textbox", { name: "Nom du projet" }).fill("demo-new");
    await page.keyboard.press("Enter");
    await button(page, "Continuer").click();
    await button(page, "Décrire le projet").click();
    await page.getByRole("textbox", { name: "Texte de départ" }).fill("Une application de notes.");
    const first = await place(page);
    expect(first).toMatchObject({ inFooter: true, seen: true });
    expect(await hidden(page)).toEqual([]);
    await button(page, "Continuer").click();
    await expect(button(page, "Copier le prompt et votre texte")).toBeVisible();
    expect(await place(page)).toEqual(first);
  });
}

test("the first launch has its main button at the same place", async ({ page }) => {
  for (const [width, height] of windows) {
    await page.setViewportSize({ width, height });
    await open(page, "#/welcome");
    expect(await place(page), `${width}`).toMatchObject({ inFooter: true, seen: true });
    expect(await hidden(page), `${width}`).toEqual([]);
  }
});

test("Enter sends a form whose button is in the footer", async ({ page }) => {
  await linkGithub(page);
  await page.goto("/#/new-project");
  await page.getByRole("textbox", { name: "Nom du projet" }).fill("demo-no-key");
  await page.keyboard.press("Enter");
  await button(page, "Continuer").click();
  await button(page, "Créer une clé SSH").click();
  // Two fields: only a default button makes Enter send them.
  await page.getByLabel("Phrase secrète", { exact: true }).fill("short");
  await page.keyboard.press("Enter");
  await expect(page.getByText("Il faut 12 caractères au moins.")).toBeVisible();
});

test("a press of the pointer just above the footer does not move what is under it", async ({ page }) => {
  await linkGithub(page);
  await page.setViewportSize({ width: 800, height: 450 });
  await page.goto("/#/tasks/new");
  const list = page.locator(".dialog .select-field").nth(2);
  await expect(list).toBeVisible();
  // Its bottom touches the footer: seen whole, but within the room that the keyboard keeps there.
  await list.evaluate((one) => {
    const footer = document.querySelector(".dialog .dialog-actions")!.getBoundingClientRect();
    one.closest(".dialog")!.scrollTop += one.getBoundingClientRect().bottom - footer.top;
  });
  const before = (await list.boundingBox())!;
  await page.mouse.move(before.x + 20, before.y + before.height - 4);
  await page.mouse.down();
  await page.waitForTimeout(150);
  expect((await list.boundingBox())!.y).toBeCloseTo(before.y, 0);
  await page.mouse.up();
  await expect(page.locator(".select-popup")).toBeVisible();
});
