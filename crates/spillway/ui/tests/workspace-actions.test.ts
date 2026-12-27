import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient } from "../src/data/client";
import { choose, mount, unmountAll } from "./mount";

afterEach(unmountAll);

const SLOW = { timeout: 20_000 };

async function open(hash: string, client = fakeClient()) {
  const screen = mount(client, hash);
  await screen.findByRole("heading", { level: 1 });
  await expect.poll(() => screen.queryByText("Chargement…"), SLOW).toBeNull();
  return screen;
}

/** A deletion asks only after a long press: held, then confirmed. */
async function holdAndConfirm(button: HTMLElement, name?: string) {
  const user = userEvent.setup();
  button.focus();
  await user.keyboard("[Enter>]");
  const dialog = await page.findByRole("alertdialog", {}, SLOW);
  await user.keyboard("[/Enter]");
  let confirm = within(dialog).getAllByRole("button")[1]!;
  if (name) {
    // Nothing happens until the name is typed.
    await user.click(confirm);
    expect(confirm.getAttribute("aria-disabled")).toBe("true");
    expect(page.queryByRole("alertdialog")).toBeTruthy();
    await user.type(within(dialog).getByRole("textbox"), name);
    confirm = within(dialog).getAllByRole("button")[1]!;
  }
  await user.click(confirm);
}

const row = (_: unknown, slug: string) =>
  document.querySelector(`th a[href$="%2F${slug}"]`)!.closest("tr") as HTMLElement;

describe("the actions of a workspace", () => {
  it("opens the URL of a running workspace only, and says why not", async () => {
    const client = fakeClient();
    const opened = vi.spyOn(client, "openWorkspace");
    const user = userEvent.setup();
    const screen = await open("#/workspaces", client);
    await user.click(screen.getByRole("button", { name: "Ouvrir demo-site-fix-login" }));
    expect(opened).toHaveBeenCalledWith("local", "demo-site-fix-login");
    expect(await screen.findByText("Ouverture demandée dans le navigateur.")).toBeTruthy();

    const stopped = screen.getByRole("button", { name: "Ouvrir demo-lib-docs-readme" });
    expect(stopped.getAttribute("aria-disabled")).toBe("true");
    await user.click(stopped);
    expect(opened).toHaveBeenCalledTimes(1);
    // Said in the row: its description beside the button is only for a screen reader.
    const said = within(stopped.closest("td")!).getAllByRole("status")[0]!;
    expect(said.textContent).toBe("Pas d'URL à ouvrir.");
  });

  it("offers no action where the environment does not answer", async () => {
    const screen = await open("#/workspaces");
    const stale = row(screen, "demo-api-feat-tokens");
    expect(stale.textContent).toContain("Aucune action : l'environnement ne répond pas.");
    expect(within(stale).queryByRole("button", { name: /Ouvrir|Supprimer|Redémarrer/ })).toBeNull();
  });

  it("starts a stopped or failed workspace again from its row menu", async () => {
    const client = fakeClient();
    const started = vi.spyOn(client, "startWorkspace");
    const user = userEvent.setup();
    const screen = await open("#/workspaces", client);
    expect(screen.queryByRole("button", { name: "Redémarrer demo-site-fix-login" })).toBeNull();
    await user.click(screen.getByLabelText("Autres actions sur demo-lib-docs-readme"));
    await user.click(screen.getByRole("button", { name: "Redémarrer demo-lib-docs-readme" }));
    expect(started).toHaveBeenCalledWith({
      environment: "local",
      project: "demo-lib",
      branch: "docs/readme",
    });
    expect(await screen.findByText("Atelier demo-lib-docs-readme démarré.", {}, SLOW)).toBeTruthy();
    expect(
      screen.getByRole("button", { name: "Relancer le démarrage de demo-site-feat-export" }),
    ).toBeTruthy();
  });

  it("shows why a removal from the row menu is refused", async () => {
    const screen = await open("#/workspaces");
    await holdAndConfirm(screen.getByRole("button", { name: "Supprimer demo-site-fix-login" }));
    expect((await screen.findByRole("alert", {}, SLOW)).textContent).toContain("Le worktree contient des changements non enregistrés");
  });

  it("probes the URL from the workspace screen", async () => {
    const user = userEvent.setup();
    const screen = await open("#/workspaces/local%2Fdemo-site-fix-login");
    await user.click(screen.getByRole("button", { name: "Tester demo-site-fix-login.dev.example.com" }));
    expect(await screen.findByText("Répond (200)", {}, SLOW)).toBeTruthy();
  });
});

describe("what is left without an application", () => {
  const worktree = "/home/agent/spillway/demo-api/worktrees/demo-api-fix-headers";

  it("removes a route once confirmed", async () => {
    const screen = await open("#/workspaces");
    const name = "Supprimer l'URL demo-old.dev.example.com";
    await holdAndConfirm(await screen.findByRole("button", { name }, SLOW));
    expect(await screen.findByText("URL supprimée.", {}, SLOW)).toBeTruthy();
    expect(screen.queryByRole("button", { name })).toBeNull();
  });

  it("probes a leftover route", async () => {
    const user = userEvent.setup();
    const screen = await open("#/workspaces");
    const name = "Tester demo-old.dev.example.com";
    await user.click(await screen.findByRole("button", { name }, SLOW));
    expect(await screen.findByText("Ne répond pas (502)", {}, SLOW)).toBeTruthy();
  });

  it("offers nothing on the worktree of a silent environment", async () => {
    const screen = await open("#/workspaces");
    await screen.findByRole("region", { name: "Tableau des restes" }, SLOW);
    expect(screen.queryByRole("button", { name: `Supprimer le worktree ${worktree}` })).toBeNull();
  });

  it("removes a worktree, or keeps the reason of the refusal on its row", async () => {
    const left = (path: string, dirty: number) => ({
      path,
      project: "demo-lib",
      branch: "old",
      workspace: null,
      main: false,
      dirty: dirty > 0,
      dirty_files: dirty,
      ahead: null,
    });
    const screen = await open(
      "#/workspaces",
      fakeClient({ worktrees: { local: [left("/w/clean", 0), left("/w/dirty", 2)] } }),
    );
    const dirty = "Supprimer le worktree /w/dirty";
    await holdAndConfirm(await screen.findByRole("button", { name: dirty }, SLOW));
    expect((await screen.findByRole("alert", {}, SLOW)).textContent).toContain("Le worktree contient des changements non enregistrés");
    await holdAndConfirm(screen.getByRole("button", { name: "Supprimer le worktree /w/clean" }));
    expect(await screen.findByText("Worktree supprimé.", {}, SLOW)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Supprimer le worktree /w/clean" })).toBeNull();
    expect(screen.getByRole("button", { name: dirty })).toBeTruthy();
  });
});

describe("a new workspace", () => {
  it("is created from a clone, then shown", async () => {
    const user = userEvent.setup();
    await open("#/workspaces/new");
    await choose(user, page.getByRole("combobox", { name: "Environnement" }), /^local · /);
    await user.type(page.getByRole("textbox", { name: "Branche" }), "feat/new");
    await user.click(page.getByRole("button", { name: "Créer l'atelier" }));
    await expect
      .poll(() => page.getByRole("heading", { level: 1 }).textContent, SLOW)
      .toBe("feat/new");
  });

  it("shows why it is refused and keeps what was typed", async () => {
    const user = userEvent.setup();
    await open("#/workspaces/new");
    const branch = page.getByRole("textbox", { name: "Branche" }) as HTMLInputElement;
    await user.type(branch, "-bad");
    await user.click(page.getByRole("button", { name: "Créer l'atelier" }));
    expect((await page.findByRole("alert", {}, SLOW)).textContent).toContain("invalid_branch");
    expect(branch.value).toBe("-bad");
  });
});

describe("removing an environment", () => {
  it("is not offered for this workstation, with the reason", async () => {
    const screen = await open("#/environments/local");
    const button = screen.getByRole("button", { name: "Retirer l'environnement" });
    expect(button.getAttribute("aria-disabled")).toBe("true");
    expect(screen.getByText("L'environnement local est ce poste : il ne peut pas être retiré.")).toBeTruthy();
  });

  it("goes back to the list without it, once confirmed", async () => {
    const screen = await open("#/environments/dev-server-2");
    await holdAndConfirm(screen.getByRole("button", { name: "Retirer l'environnement" }), "dev-server-2");
    expect(await screen.findByText("Environnement dev-server-2 retiré.", {}, SLOW)).toBeTruthy();
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Environnements");
    expect(screen.queryByRole("link", { name: "dev-server-2" })).toBeNull();
  });
});
