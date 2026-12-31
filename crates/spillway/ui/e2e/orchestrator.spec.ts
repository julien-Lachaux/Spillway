import { axeViolations, expect, open, test } from "./fixtures";

const stop = { name: "Arrêter l'orchestrateur de ce poste" };
const start = { name: "Démarrer l'orchestrateur de ce poste" };

test("stops the orchestrator of the workstation, and starts it again from a new task, by keyboard", async ({ page }) => {
  await open(page, "#/orchestrator");
  const own = page.getByRole("region", { name: "Orchestrateur de ce poste" });
  await own.getByRole("button", stop).press("Enter");
  const question = page.getByRole("alertdialog", { name: "Arrêter l'orchestrateur de ce poste ?" });
  await expect(question).toContainText("Tâches en cours");
  expect(await axeViolations(page)).toEqual([]);
  await question.getByRole("button", { name: "Arrêter" }).press("Enter");
  await expect(own).toContainText("Arrêté");

  await page.getByRole("link", { name: "Nouvelle tâche" }).first().press("Enter");
  const steps = page.getByRole("region", { name: "Avant de lancer une tâche" });
  await expect(steps).toBeVisible();
  await expect(page.getByRole("button", { name: "Créer la tâche" })).toHaveCount(0);
  expect(await axeViolations(page)).toEqual([]);
  await steps.getByRole("button", start).press("Enter");
  await expect(page.getByRole("button", { name: "Créer la tâche" })).toBeVisible();
  // What is still missing for this project stays above the form.
  await expect(steps.getByRole("listitem").filter({ hasText: "Un orchestrateur en marche" })).toContainText("Prêt");
});
