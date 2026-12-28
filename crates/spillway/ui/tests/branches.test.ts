import { within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient, type FakeData } from "../src/data/client";
import { branchPage, onGithub } from "../src/github";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

const HERE = "local/demo-site-fix-login";
const PAGE = "#/workspaces/local%2Fdemo-site-fix-login";
const merged = { number: 7, title: "A change", state: "merged", commit: "abc" } as const;

/** What the page of the workspace says of its branch. */
async function shown(data: Partial<FakeData>, client = fakeClient(data)) {
  const screen = mount(client, PAGE);
  const line = (await screen.findByText("Branche")).nextElementSibling as HTMLElement;
  await expect.poll(() => line.textContent).not.toBe("");
  return line;
}

describe("the page of a branch on GitHub", () => {
  it("has an address where the name is only a name", () => {
    expect(branchPage("acme/demo", "feat/search")).toBe("https://github.com/acme/demo/tree/feat/search");
    expect(branchPage("acme/demo", "a#b?c%d'é")).toBe("https://github.com/acme/demo/tree/a%23b%3Fc%25d%27%C3%A9");
    expect(onGithub("github/acme/demo")).toBe("acme/demo");
    for (const other of ["gitlab/acme/demo", "github/acme", "github/acme/demo/x", "github/../demo", "github/a b/c", null])
      expect(onGithub(other), String(other)).toBeNull();
  });

  it("opens from the page of a workspace, in the browser", async () => {
    const line = await shown({});
    const link = await within(line).findByRole("link", { name: /^fix\/login.*navigateur/ });
    expect(link.getAttribute("href")).toBe("https://github.com/acme/demo-site/tree/fix/login");
    expect(link.getAttribute("target")).toBe("_blank");
    expect(await axeViolations()).toEqual([]);
  });

  it.each([
    ["never sent", { branch: false, pull_request: null }, "fix/login (pas encore sur GitHub)"],
    ["erased after its merge", { branch: false, pull_request: merged }, "fix/login (supprimée de GitHub)"],
  ])("says why there is none: %s", async (_, found, words) => {
    const line = await shown({ on_github: { [HERE]: found } });
    await expect.poll(() => line.textContent?.trim()).toBe(words);
    expect(within(line).queryByRole("link")).toBeNull();
  });

  it("is still offered when GitHub does not answer", async () => {
    const line = await shown({ on_github: null });
    expect(await within(line).findByRole("link")).toBeTruthy();
  });

  it("is not offered for another forge", async () => {
    const environments = structuredClone(await fakeClient().listEnvironments());
    environments[0]!.repositories!.find((r) => r.project === "demo-site")!.remote = "gitlab/acme/demo-site";
    const line = await shown({ environments });
    expect(line.textContent?.trim()).toBe("fix/login");
    expect(within(line).queryByRole("link")).toBeNull();
  });

  it("opens from the list, beside the name that opens the workspace", async () => {
    const screen = mount(fakeClient(), "#/projects/demo-site");
    const link = await screen.findByRole("link", { name: /^fix\/login :\s*GitHub/ });
    expect(link.getAttribute("href")).toBe("https://github.com/acme/demo-site/tree/fix/login");
    expect(screen.queryByRole("link", { name: /^feat\/export :\s*GitHub/ })).toBeNull();
  });

  it("asks GitHub again when the operator asks for a reading", async () => {
    const client = fakeClient();
    const read = vi.spyOn(client, "workspacesOnGithub");
    const screen = mount(client, PAGE);
    await userEvent.setup().click(await screen.findByRole("button", { name: "Actualiser" }));
    await expect.poll(() => read.mock.calls.at(-1)).toEqual([true]);
  });

  it("opens from a task once its branch is sent", async () => {
    const { items } = await fakeClient().tasks();
    const published = (state: string) => ({
      tasks: items.map((t) =>
        t.task.id === "t-6" ? { ...t, task: { ...t.task, pull_request: { number: 7, title: "x", state } } } : t,
      ),
    });
    const of = async (data: Partial<FakeData>) => {
      unmountAll();
      const screen = mount(fakeClient(data), `#/tasks/${encodeURIComponent(`${items.find((t) => t.task.id === "t-6")!.orchestrator}/t-6`)}`);
      return (await screen.findByText("Branche")).nextElementSibling as HTMLElement;
    };
    expect((await of({})).textContent).toContain("(pas encore sur GitHub)");
    const link = await within(await of(published("open"))).findByRole("link");
    expect(link.getAttribute("href")).toBe("https://github.com/acme/demo-site/tree/task/20261223-empty-cart");
    // Its workspace is gone: nothing tells whether GitHub still has the branch.
    expect((await of(published("merged"))).textContent?.trim()).toBe("task/20261223-empty-cart");
  });
});
