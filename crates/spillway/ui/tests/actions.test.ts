import userEvent from "@testing-library/user-event";
import { screen as page, within } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";

import { fakeClient } from "../src/data/client";
import fake from "../src/data/fake.json";
import type { EnvironmentSnapshot } from "../src/data/types";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

const remove = "Supprimer l'atelier";
const clean = "#/workspaces/local%2Fdemo-site-fix-login";

/** The fake data with every worktree of `local` clean. */
const cleanWorktrees = () => ({
  ...fake.worktrees,
  local: fake.worktrees.local.map((t) => ({ ...t, dirty: false, dirty_files: 0 })),
});

/** A deletion asks only after a long press. */
async function hold(user: ReturnType<typeof userEvent.setup>, button: HTMLElement) {
  button.focus();
  await user.keyboard("[Enter>]");
  await page.findByRole("alertdialog", {}, { timeout: 2000 });
  await user.keyboard("[/Enter]");
}

async function confirm(user: ReturnType<typeof userEvent.setup>, label: string) {
  const dialog = await page.findByRole("alertdialog");
  await user.click(within(dialog).getByRole("button", { name: label }));
}

describe("the actions", () => {
  it("removes a workspace after a confirmation, then says so", async () => {
    const user = userEvent.setup();
    const client = fakeClient({ worktrees: cleanWorktrees() } as never);
    const screen = mount(client, clean);
    await hold(user, await screen.findByRole("button", { name: remove }));
    await confirm(user, "Supprimer");
    expect(await screen.findByText("Atelier demo-site-fix-login supprimé.")).toBeTruthy();
    expect(screen.getByText("Cet atelier n'est pas connu.")).toBeTruthy();
  });

  it("removes nothing when the confirmation is cancelled", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const screen = mount(client, clean);
    const button = await screen.findByRole("button", { name: remove });
    await hold(user, button);
    const dialog = await page.findByRole("alertdialog");
    expect(await axeViolations()).toEqual([]);
    await user.click(within(dialog).getByRole("button", { name: "Annuler" }));
    await expect.poll(() => document.activeElement).toBe(button);
    const [local] = await client.listEnvironments();
    expect(local!.workspaces!.some((w) => w.slug === "demo-site-fix-login")).toBe(true);
  });

  it("shows why a removal is refused", async () => {
    const user = userEvent.setup();
    const worktrees = {
      ...fake.worktrees,
      local: fake.worktrees.local.map((t) => ({ ...t, dirty: true, dirty_files: 1 })),
    };
    const screen = mount(fakeClient({ worktrees } as never), clean);
    await hold(user, await screen.findByRole("button", { name: remove }));
    await confirm(user, "Supprimer");
    expect((await screen.findByRole("alert")).textContent).toContain("Le worktree contient des changements non enregistrés");
  });

  it("offers nothing on a silent environment, and the client refuses", async () => {
    const [local] = fake.environments as unknown as EnvironmentSnapshot[];
    const environments = [{ ...local!, status: "stale" as const }];
    const client = fakeClient({ environments });
    const screen = mount(client, clean);
    await screen.findByRole("heading", { level: 1, name: "fix/login" });
    expect(screen.queryByRole("button", { name: remove })).toBeNull();
    await expect(client.workspaceDown("local", "demo-site-fix-login")).rejects.toThrow();
    await expect(client.retryTask("local", "t-2")).rejects.toThrow();
    await expect(client.checkEnvironment("local")).rejects.toThrow();
  });

  it("retries a failed task, which then stops waiting for the operator", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const screen = mount(client, "#/tasks/local%2Ft-2");
    await user.click(await screen.findByRole("button", { name: "Relancer la tâche" }));
    expect(await screen.findByText("Tâche remise en attente.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Relancer la tâche" })).toBeNull();
    expect((await client.attention()).some((i) => i.type === "task-failed")).toBe(false);
  });

  it("approves a task, and stops one after a confirmation", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const screen = mount(client, "#/tasks/local%2Ft-4");
    await user.click(await screen.findByRole("button", { name: "Valider le niveau 5" }));
    expect(await screen.findByText("Tâche validée.")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Arrêter la tâche" }));
    await confirm(user, "Arrêter la tâche");
    expect(await screen.findByText("Tâche arrêtée.")).toBeTruthy();
    expect(screen.getByText("En échec")).toBeTruthy();
  });

  it("marks a notification as read, and keeps the focus on it", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/notifications");
    const name = "Environnement dev-server-2 injoignable";
    await user.click(await screen.findByRole("button", { name: /^Toutes/ }));
    await user.click(await screen.findByRole("button", { name: `Marquer lue : ${name}` }));
    const read = await screen.findByRole("button", { name: `Marquer non lue : ${name}` });
    expect(document.activeElement).toBe(read);
    await user.click(read);
    const again = await screen.findByRole("button", { name: `Marquer lue : ${name}` });
    expect(document.activeElement).toBe(again);
  });

  it("gives the focus to the next notification when one leaves the unread list, then to the title", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/notifications");
    const rows = () => screen.queryAllByRole("button", { name: /^Marquer lue : / });
    await expect.poll(() => rows().length).toBeGreaterThan(1);
    for (let left = rows().length - 1; left > 0; left -= 1) {
      await user.click(rows()[0]!);
      await expect.poll(() => rows().length).toBe(left);
      await expect.poll(() => document.activeElement).toBe(rows()[0]);
    }
    await user.click(rows()[0]!);
    await expect.poll(() => document.activeElement).toBe(screen.getByRole("heading", { level: 1 }));
  });

  it("runs the checks of a reachable environment", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/environments/dev-server-1");
    await user.click(await screen.findByRole("button", { name: "Vérifier la connexion" }));
    expect(await screen.findByText("Vérifications refaites.")).toBeTruthy();
  });

  it("checks an environment that does not answer, until it does", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const list = client.listEnvironments;
    let back = false;
    client.listEnvironments = async () =>
      (await list()).map((e) => (back && e.name === "dev-server-2" ? { ...e, status: "ok" as const, reason: null } : e));
    client.checkEnvironment = async () => {
      if (!back) throw new Error("timed out (unreachable)");
    };
    const screen = mount(client, "#/environments/dev-server-2");
    const check = await screen.findByRole("button", { name: "Vérifier la connexion" });
    await user.click(check);
    expect((await screen.findByRole("alert")).textContent).toContain("timed out");
    expect(document.activeElement).toBe(check);

    back = true;
    await user.click(check);
    expect(await screen.findByText("Vérifications refaites.")).toBeTruthy();
    expect(document.querySelector(".banner")).toBeNull();
    expect(check.isConnected).toBe(true);
  });
});
