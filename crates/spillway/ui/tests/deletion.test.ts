// A deletion asks first, wherever it is offered.
import userEvent from "@testing-library/user-event";
import { fireEvent, screen as page, within } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient, type DataClient } from "../src/data/client";
import fake from "../src/data/fake.json";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

const readme = "#/workspaces/local%2Fdemo-lib-docs-readme";
const data = {
  worktrees: {
    ...fake.worktrees,
    "dev-server-1": [
      { path: "/w/old", project: "demo-site", branch: "old", workspace: null, main: false, dirty: false, dirty_files: 0, ahead: null },
    ],
  },
  on_github: {
    "local/demo-lib-docs-readme": {
      branch: false,
      pull_request: { number: 36, title: "Explain how to install", state: "merged" as const, commit: "8d31e7c2".repeat(5) },
    },
  },
};

describe("a deletion", () => {
  it.each<[string, string, string | RegExp, keyof DataClient]>([
    ["a workspace, on its page", readme, "Supprimer l'atelier", "workspaceDown"],
    ["a merged workspace", readme, "Supprimer l'atelier", "workspaceDownMerged"],
    ["a workspace, in a table", "#/environments/local", "Supprimer demo-lib-docs-readme", "workspaceDown"],
    ["a leftover worktree", "#/environments/dev-server-1", /^Supprimer le worktree/, "removeWorktree"],
    ["a leftover address", "#/environments/dev-server-1", /^Supprimer l'URL/, "removeRoute"],
    ["an environment", "#/environments/dev-server-2", "Retirer l'environnement", "removeEnvironment"],
  ])("of %s asks at the first click, starting on the answer that changes nothing", async (_, hash, name, command) => {
    const user = userEvent.setup();
    const client = fakeClient(data);
    const run = vi.spyOn(client, command);
    mount(client, hash);
    // The one of the card of the pull request comes after the one of the page.
    const button = (await vi.waitFor(async () => {
      const found = page.getAllByRole("button", { name });
      if (command === "workspaceDownMerged") expect(found).toHaveLength(2);
      return found;
    })).at(command === "workspaceDownMerged" ? 1 : 0)!;
    expect(button.classList).toContain("danger");
    await user.click(button);
    const cancel = within(await page.findByRole("alertdialog")).getByRole("button", { name: "Annuler" });
    await expect.poll(() => document.activeElement).toBe(cancel);
    await user.click(cancel);
    await expect.poll(() => page.queryByRole("alertdialog")).toBeNull();
    expect(run).not.toHaveBeenCalled();
  });

  it.each(["Enter", "Space"])("asks with %s, and its repetition answers nothing", async (key) => {
    const user = userEvent.setup();
    mount(fakeClient(), readme);
    const button = await page.findByRole("button", { name: "Supprimer l'atelier" });
    button.focus();
    await user.keyboard(`[${key}]`);
    const cancel = within(await page.findByRole("alertdialog")).getByRole("button", { name: "Annuler" });
    await expect.poll(() => document.activeElement).toBe(cancel);
    expect(fireEvent.keyDown(cancel, { key: key === "Space" ? " " : key, repeat: true })).toBe(false);
    expect(await axeViolations()).toEqual([]);
    await user.click(cancel);
    await expect.poll(() => document.activeElement).toBe(button);
  });
});

describe("an action under way", () => {
  it("is announced until it ends", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    let finish = () => {};
    client.retryTask = () => new Promise<void>((done) => (finish = done));
    const screen = mount(client, "#/tasks/local%2Ft-2");
    await user.click(await screen.findByRole("button", { name: "Relancer la tâche" }));
    const pending = await screen.findByText("En cours : Relancer la tâche…");
    expect(pending.getAttribute("role")).toBe("status");
    finish();
    await expect.poll(() => screen.queryByText("En cours : Relancer la tâche…")).toBeNull();
  });
});
