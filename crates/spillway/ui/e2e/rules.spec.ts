import { axeViolations, expect, open, test, title } from "./fixtures";

test("a rule is enabled and its history opened by the keyboard", async ({ page }) => {
  await open(page, "#/rules/demo-site");
  const toggle = page.getByRole("switch", { name: "Relecture à l'ouverture d'une pull request sur local" });
  await toggle.focus();
  await page.keyboard.press("Space");
  await expect(toggle).toBeChecked();
  await expect(toggle).toBeFocused();
  await expect(page.getByText("activée sur local")).toBeVisible();

  const card = page.getByRole("region", { name: "Audit nocturne des dépendances", exact: true });
  await card.locator("summary").focus();
  await page.keyboard.press("Enter");
  await expect(card.getByRole("table")).toContainText("Heure manquée");
  expect(await axeViolations(page)).toEqual([]);
});

test("the name of an agent leads to its definition, turned off or not", async ({ page }) => {
  await open(page, "#/rules/demo-api");
  await page.getByRole("link", { name: "Relecteur de version" }).first().click();
  await expect(title(page)).toHaveText("demo-api");
  const agent = page.locator("#agent-review-release");
  await expect(agent).toBeFocused();
  await expect(agent).toBeInViewport();
  await page.goBack();
  await page.getByRole("link", { name: "Relecteur sécurité" }).click();
  await expect(page.locator("#agent-review-security")).toBeFocused();
});
