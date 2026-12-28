import { accents } from "../src/display";
import { axeViolations, expect, open, test, title } from "./fixtures";

const drawn = "data-zoom";

test("the wheel with Ctrl zooms from any screen, says it, and the next start keeps it", async ({ page }) => {
  await open(page, "#/overview");
  const root = page.locator("html");
  await page.mouse.move(700, 400);
  await page.mouse.wheel(0, 100);
  await expect(root).not.toHaveAttribute(drawn);
  await page.keyboard.down("Control");
  await page.mouse.wheel(0, -120);
  await page.keyboard.up("Control");
  await expect(root).toHaveAttribute(drawn, "1.1");
  const note = page.locator(".zoom-note");
  await expect(note).toHaveText(/Zoom 110/);
  expect(await axeViolations(page)).toEqual([]);
  await expect(note).toHaveText("");
  await page.reload();
  await expect(title(page)).toBeVisible();
  await expect(root).toHaveAttribute(drawn, "1.1");
});

test("the settings and the keys change the zoom, with the keyboard alone", async ({ page }) => {
  await open(page, "#/configuration/display");
  const root = page.locator("html");
  await page.getByRole("button", { name: "Agrandir l'affichage" }).press("Enter");
  await expect(root).toHaveAttribute(drawn, "1.1");
  await page.getByRole("button", { name: "Réduire l'affichage" }).press("Enter");
  await page.keyboard.press("Control+-");
  await expect(root).toHaveAttribute(drawn, "0.9");
  await expect(page.getByRole("group", { name: "Zoom" })).toContainText("90");
  await page.keyboard.press("Control+0");
  await expect(root).toHaveAttribute(drawn, "1");
  expect(await axeViolations(page)).toEqual([]);
});

test("the first launch and a dialog can be zoomed too", async ({ page }) => {
  await page.goto("/#/welcome");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await page.keyboard.press("Control++");
  await expect(page.locator("html")).toHaveAttribute(drawn, "1.1");
  await open(page, "#/tasks/new");
  await expect(page.getByRole("dialog")).toBeVisible();
  await page.keyboard.press("Control++");
  await expect(page.locator("html")).toHaveAttribute(drawn, "1.25");
  await expect(page.locator(".zoom-note")).toHaveText(/Zoom 125/);
});

test("the main colour is chosen with the arrows, everywhere at once, and the next start keeps it", async ({ page }) => {
  await open(page, "#/configuration/display");
  const root = page.locator("html");
  const drawn = () => page.locator(".gauge-fill").first().evaluate((bar) => getComputedStyle(bar).fill);
  const pink = await drawn();
  await page.getByRole("radio", { name: "Rose" }).focus();
  await page.keyboard.press("ArrowRight");
  await expect(page.getByRole("radio", { name: "Violet" })).toBeChecked();
  await expect(root).toHaveAttribute("data-accent", "violet");
  expect(await drawn()).not.toBe(pink);
  await page.reload();
  await expect(title(page)).toBeVisible();
  await expect(root).toHaveAttribute("data-accent", "violet");
  await expect(page.getByRole("radio", { name: "Violet" })).toBeChecked();
});

for (const accent of accents) {
  test(`has no axe violation in ${accent}`, async ({ page }) => {
    await page.addInitScript((kept) => localStorage.setItem("spillway.display.accent", kept), accent);
    for (const hash of ["#/configuration/display", "#/overview", "#/tasks/new"]) {
      await open(page, hash);
      await expect(page.locator("html")).toHaveAttribute("data-accent", accent);
      expect(await axeViolations(page), hash).toEqual([]);
    }
  });
}
