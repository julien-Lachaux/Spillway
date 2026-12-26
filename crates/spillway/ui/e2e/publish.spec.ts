import type { Page } from "@playwright/test";

import { axeViolations, expect, open, test, title } from "./fixtures";

const here = "#/tasks/local%2Ft-6";
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });

/** By keyboard only: the title chosen makes the fake client succeed or stop. */
async function publish(page: Page, named: string) {
  await open(page, here);
  await button(page, "Publier…").focus();
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Publier cette tâche ?" });
  await expect(dialog.getByLabel("Titre de la pull request")).toBeFocused();
  await expect(dialog).toContainText("acme/demo-site");
  expect(await axeViolations(page)).toEqual([]);
  await page.keyboard.press("ControlOrMeta+A");
  await page.keyboard.type(named);
  await page.keyboard.press("Enter");
  await expect(dialog).toHaveCount(0);
}

test.describe("publishing a reviewed task", () => {
  test("goes to the pull request, which GitHub then ends", async ({ page }) => {
    await publish(page, "Empty cart");
    await expect(page.getByRole("heading", { name: "Pull request #42 ouverte" })).toBeFocused();
    await expect(title(page)).toHaveText("Empty cart message");
    expect(await axeViolations(page)).toEqual([]);
    await button(page, "Vérifier maintenant").click();
    await expect(page.getByText(/^Vérifiée à .* : toujours ouverte\.$/)).toBeVisible();
  });

  for (const [named, said, next] of [
    ["moved", "La branche a changé depuis la relecture.", "Demander une nouvelle relecture"],
    ["check", "Le contrôle avant envoi du dépôt a échoué.", "Demander une nouvelle relecture"],
    ["version", "ce poste n'a pas pu installer", "Réessayer"],
    ["outdated", "Un autre commit a été relu", "Relire le récapitulatif"],
    ["locked", "protégée par une phrase secrète", "Saisir la phrase secrète"],
    ["offline", "GitHub est injoignable. Rien n'a été envoyé.", "Réessayer"],
    ["forbidden", "La branche est sur GitHub", "Réessayer"],
  ] as const) {
    test(`stops on "${named}" with the next thing to do`, async ({ page }) => {
      await publish(page, named);
      await expect(page.getByRole("alert")).toContainText(said);
      await expect(button(page, next)).toBeFocused();
      expect(await axeViolations(page)).toEqual([]);
    });
  }
});
