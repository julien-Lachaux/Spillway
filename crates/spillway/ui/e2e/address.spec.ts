import { axeViolations, expect, linkGithub, open, test } from "./fixtures";

test("a deployment ends with a large button that opens the workspace", async ({ page }) => {
  await linkGithub(page);
  await page.goto("/#/new-project");
  await page.getByRole("textbox", { name: "Nom du projet" }).fill("demo-new");
  await page.keyboard.press("Enter");
  for (const name of ["Continuer", "Décrire le projet", "Passer, je le ferai plus tard", "Copier la clé et ouvrir GitHub", "Continuer"]) {
    await page.getByRole("button", { name }).press("Enter");
  }
  const url = "https://demo-new-first-workspace.dev.example.com";
  const ready = page.locator(".ready-address");
  await expect(ready.getByText(url)).toBeVisible();
  const link = ready.getByRole("link", { name: "Ouvrir l'atelier" });
  await expect(link).toHaveAttribute("href", url);
  for (const [width, height] of [[1280, 800], [800, 600], [640, 400]] as const) {
    await page.setViewportSize({ width, height });
    await link.focus();
    await expect(link).toBeInViewport({ ratio: 0.9 });
    expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBeLessThanOrEqual(0);
  }
  expect(await axeViolations(page)).toEqual([]);
});

test("the address of a workspace opens, and its row keeps the copy in its menu", async ({ page }) => {
  await open(page, "#/projects/demo-site");
  const row = page.getByRole("row", { name: /fix\/login/ }).first();
  const link = row.getByRole("link", { name: /^demo-site-fix-login.*ouvre dans le navigateur/ });
  await expect(link).toHaveAttribute("href", "https://demo-site-fix-login.dev.example.com");
  await expect(link).toHaveAttribute("title", "https://demo-site-fix-login.dev.example.com");
  await row.locator("summary").press("Enter");
  await expect(row.getByRole("button", { name: /^Copier l'adresse/ })).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
});
