import userEvent from "@testing-library/user-event";
import { screen as page, within } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient } from "../src/data/client";
import type { OnGithub } from "../src/data/types";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

const NAME = "Supprimer les ateliers fusionnés";
const request = (number: number, state: "open" | "merged"): OnGithub => ({
  branch: false,
  pull_request: { number, title: "A change", state, commit: "abc" },
});
/** One that is clean, one with a commit of its own, one that is not merged. */
const on_github = {
  "dev-server-1/demo-site-feat-export": request(12, "merged"),
  "local/demo-site-fix-login": request(11, "merged"),
  "dev-server-1/demo-site-feat-search": request(13, "open"),
};

async function ask(user: ReturnType<typeof userEvent.setup>) {
  (await page.findByRole("button", { name: NAME })).focus();
  await user.keyboard("[Enter>]");
  const dialog = await page.findByRole("alertdialog", {}, { timeout: 2000 });
  await user.keyboard("[/Enter]");
  return dialog;
}

describe("removing the merged workspaces of a project", () => {
  it("lists them first, removes them one by one, and says which ones stay and why", async () => {
    const user = userEvent.setup();
    const client = fakeClient({ on_github });
    const down = vi.spyOn(client, "workspaceDownMerged");
    mount(client, "#/projects/demo-site");
    const dialog = await ask(user);
    expect(within(dialog).getByRole("heading").textContent).toBe("Supprimer 2 ateliers fusionnés ?");
    expect(within(dialog).getAllByRole("listitem").map((i) => i.textContent)).toEqual([
      "fix/login sur local, pull request n° 11",
      "feat/export sur dev-server-1, pull request n° 12",
    ]);
    expect(down).not.toHaveBeenCalled();
    await user.click(within(dialog).getByRole("button", { name: "Supprimer 2 ateliers" }));

    expect(await page.findByText("1 atelier supprimé.")).toBeTruthy();
    expect(down.mock.calls).toEqual([
      ["local", "demo-site-fix-login"],
      ["dev-server-1", "demo-site-feat-export"],
    ]);
    const kept = page.getByText("1 atelier gardé").closest("[role=status]") as HTMLElement;
    expect(within(kept).getByRole("listitem").textContent).toMatch(/^fix\/login sur local : Son dernier commit/);
    expect(page.queryByRole("link", { name: "feat/export" })).toBeNull();
    expect(page.getByRole("link", { name: "fix/login" })).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
  });

  it("removes nothing when the question is answered no", async () => {
    const user = userEvent.setup();
    const client = fakeClient({ on_github });
    const down = vi.spyOn(client, "workspaceDownMerged");
    mount(client, "#/environments/dev-server-1");
    const dialog = await ask(user);
    // Those of this environment alone.
    expect(within(dialog).getAllByRole("listitem")).toHaveLength(1);
    await user.click(within(dialog).getByRole("button", { name: "Annuler" }));
    expect(down).not.toHaveBeenCalled();
  });

  it.each([
    ["none is merged", { "dev-server-1/demo-site-feat-search": request(13, "open") }],
    ["GitHub does not answer", null],
  ])("is not offered when %s", async (_, known) => {
    const client = fakeClient({ on_github: known });
    const asked = vi.spyOn(client, "workspacesOnGithub");
    mount(client, "#/projects/demo-site");
    await page.findByRole("link", { name: "fix/login" });
    await expect.poll(() => asked.mock.results.length).toBeGreaterThan(0);
    await asked.mock.results[0]!.value;
    expect(page.queryByRole("button", { name: NAME })).toBeNull();
  });
});
