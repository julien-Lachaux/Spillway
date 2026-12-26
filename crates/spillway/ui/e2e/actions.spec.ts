import type { Page } from "@playwright/test";

import { axeViolations, expect, holdWithPointer, open, test, title } from "./fixtures";

const remove = "Supprimer l'atelier";
const clean = "#/workspaces/local%2Fdemo-lib-docs-readme";
const dirty = "#/workspaces/local%2Fdemo-site-fix-login";

const dialog = (page: Page) => page.getByRole("alertdialog");
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });

/** A deletion asks only after a long press: the focused button, held with a key. */
async function hold(page: Page, key = "Enter") {
  await page.keyboard.down(key);
  await expect(dialog(page)).toBeVisible();
  await page.keyboard.up(key);
}

test.describe("the confirm dialog", () => {
  test("is modal, starts on cancel and returns the focus", async ({ page }, info) => {
    await open(page, clean);
    const trigger = button(page, remove);
    await trigger.focus();
    await page.keyboard.press("Enter");
    await expect(page.getByText("Suppression annulée : relâché trop tôt.")).toBeVisible();
    await expect(dialog(page)).toHaveCount(0);
    await hold(page);
    const cancel = dialog(page).getByRole("button", { name: "Annuler" });
    const confirm = dialog(page).getByRole("button", { name: "Supprimer", exact: true });
    await expect(dialog(page)).toHaveAccessibleName("Supprimer demo-lib-docs-readme ?");
    await expect(dialog(page)).toContainText("La branche est conservée.");
    await expect(cancel).toBeFocused();
    if (process.env.E2E_SHOTS) {
      await page.screenshot({ path: `${process.env.E2E_SHOTS}/${info.project.name}/confirm-dialog.png` });
    }
    expect(await axeViolations(page)).toEqual([]);
    // The focus stays inside, both ways.
    for (const key of ["Tab", "Tab", "Tab", "Shift+Tab", "Shift+Tab", "Shift+Tab"]) {
      await page.keyboard.press(key);
      await expect(dialog(page).locator(":focus")).toHaveCount(1);
    }
    await page.keyboard.press("Escape");
    await expect(dialog(page)).toHaveCount(0);
    await expect(trigger).toBeFocused();

    await hold(page, "Space");
    await expect(confirm).toBeVisible();
    await cancel.click();
    await expect(dialog(page)).toHaveCount(0);
    await expect(trigger).toBeFocused();
    await expect(title(page)).toHaveText("docs/readme");
  });

  test("removes a workspace once confirmed, by keyboard only", async ({ page }) => {
    await open(page, clean);
    await button(page, remove).focus();
    await hold(page);
    await expect(dialog(page).getByRole("button", { name: "Annuler" })).toBeFocused();
    await page.keyboard.press("Tab");
    await page.keyboard.press("Enter");
    await expect(page.getByText("Atelier demo-lib-docs-readme supprimé.")).toBeVisible();
    await expect(page.getByText("Cet atelier n'est pas connu.")).toBeVisible();
    // What had the focus is gone with the workspace.
    await expect(title(page)).toBeFocused();
  });

  test("shows why a removal is refused", async ({ page }) => {
    await open(page, dirty);
    await holdWithPointer(page, button(page, remove));
    await dialog(page).getByRole("button", { name: "Supprimer", exact: true }).click();
    await expect(page.getByRole("alert")).toContainText("Le worktree contient des changements non enregistrés");
    await expect(page.getByRole("button", { name: "Que faire ?" })).toBeVisible();
    await expect(title(page)).toHaveText("fix/login");
  });

  test("guards the stop of a task", async ({ page }) => {
    await open(page, "#/tasks/local%2Ft-1");
    await button(page, "Arrêter la tâche").click();
    await expect(dialog(page)).toHaveAccessibleName("Arrêter « Add a search field » ?");
    await page.keyboard.press("Escape");
    await expect(page.getByText("En cours").first()).toBeVisible();
    await button(page, "Arrêter la tâche").click();
    await dialog(page).getByRole("button", { name: "Arrêter la tâche" }).click();
    await expect(page.getByText("Tâche arrêtée.")).toBeVisible();
    await expect(button(page, "Arrêter la tâche")).toHaveCount(0);
  });
});

test("runs the actions that need no confirmation", async ({ page }) => {
  await open(page, "#/tasks/local%2Ft-4");
  await button(page, "Valider le niveau 5").click();
  await expect(page.getByText("Tâche validée.")).toBeVisible();

  await open(page, "#/tasks/local%2Ft-2");
  await button(page, "Relancer la tâche").click();
  await expect(page.getByText("Tâche remise en attente.")).toBeVisible();

  await open(page, "#/environments/dev-server-1");
  await button(page, "Vérifier la connexion").click();
  await expect(page.getByText("Vérifications refaites.")).toBeVisible();

  await open(page, "#/notifications");
  const name = "Environnement dev-server-2 injoignable";
  await page.getByRole("button", { name: /^Toutes/ }).click();
  await button(page, `Marquer lue : ${name}`).click();
  await expect(button(page, `Marquer non lue : ${name}`)).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(button(page, `Marquer lue : ${name}`)).toBeFocused();
  await expect(page.getByRole("listitem").filter({ hasText: "PR #8 fusionnée" })).toBeVisible();
});

test.describe("a silent environment", () => {
  for (const environment of ["dev-server-2", "dev-server-3", "dev-server-4"]) {
    test(`offers only to check and to remove ${environment}`, async ({ page }) => {
      await open(page, `#/environments/${environment}`);
      await expect(title(page)).toHaveText(environment);
      await expect(page.locator("#page-actions").getByRole("button")).toHaveText([
        "Vérifier la connexion",
        "Retirer l'environnement",
      ]);
      // No sample is shown as current.
      await expect(page.getByText("Mesures indisponibles.")).toBeVisible();
    });
  }

  test("keeps its last known workspaces, dated, without actions", async ({ page }) => {
    await open(page, "#/environments/dev-server-2");
    await expect(page.getByText("Dernières données connues, reçues le")).toBeVisible();
    await page.getByRole("link", { name: "feat/tokens", exact: true }).click();
    await expect(title(page)).toHaveText("feat/tokens");
    await expect(button(page, remove)).toHaveCount(0);
    await expect(page.getByText("Conteneurs inconnus : l'environnement ne répond pas.")).toBeVisible();
    await page.getByRole("tab", { name: "Journaux" }).click();
    await expect(page.getByText("Journaux inconnus : l'environnement ne répond pas.")).toBeVisible();
  });

  test("is named where its data is left out", async ({ page }) => {
    for (const hash of ["#/tasks", "#/journal"]) {
      await open(page, hash);
      await expect(page.getByText(/Sans réponse, rien n'est affiché pour : .*dev-server-2/)).toBeVisible();
    }
  });
});

test("a failure goes under the actions of the page and moves none of them", async ({ page }) => {
  await open(page, "#/environments/dev-server-1");
  const [check, removal] = [button(page, "Vérifier la connexion"), button(page, "Retirer l'environnement")];
  const before = [await check.boundingBox(), await removal.boundingBox()];
  // The fake data never fails here: the place is what is looked at.
  await check.evaluate((element) => {
    const failure = Object.assign(document.createElement("span"), { className: "failure" });
    failure.textContent = "La machine ne répond pas. Vérifiez qu'elle est allumée, puis réessayez. ".repeat(3);
    element.closest(".action")!.append(failure);
  });
  const place = (await page.locator("#page-actions .failure").boundingBox())!;
  const after = [await check.boundingBox(), await removal.boundingBox()];
  expect(after[0]!.y).toBe(before[0]!.y);
  expect(after[1]!.y).toBe(after[0]!.y);
  expect(place.y).toBeGreaterThanOrEqual(after[1]!.y + after[1]!.height);
});
