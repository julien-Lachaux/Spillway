import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient, type FakeData } from "../src/data/client";
import fake from "../src/data/fake.json";
import type { BranchPullRequest, OnGithub, WorkspaceBranch } from "../src/data/types";
import { CommandFailure } from "../src/failure";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

const KEY = "local/demo-lib-docs-readme";
const PAGE = "#/workspaces/local%2Fdemo-lib-docs-readme";
const COMMIT = "8d31e7c2".repeat(5);
const pull = (state: BranchPullRequest["state"], commit = COMMIT): OnGithub => ({
  branch: state !== "merged",
  pull_request: { number: 36, title: "Explain how to install", state, commit },
});
const branch = (change: Partial<WorkspaceBranch>) => ({ branches: { [KEY]: change } });
const CREATE = { name: "Créer une pull request…" };

async function card(data: Partial<FakeData> = {}, client = fakeClient(data)) {
  mount(client, PAGE);
  const shown = (await page.findByRole("heading", { name: "Pull request" })).closest("section, article, div") as HTMLElement;
  await expect.poll(() => shown.textContent).not.toContain("Lecture de la branche");
  return shown;
}

describe("the pull request of a workspace", () => {
  it("is created after a summary, with the commit that was shown", async () => {
    const user = userEvent.setup();
    const client = fakeClient({ ...branch({ uncommitted: 2, public: true }) });
    const publish = vi.spyOn(client, "publishWorkspace");
    const shown = await card({}, client);
    expect(shown.textContent).toContain("3 commits de plus que main.");
    expect(shown.textContent).toContain("pas encore sur GitHub : Spillway l'enverra");
    await user.click(within(shown).getByRole("button", CREATE));

    const dialog = await page.findByRole("dialog");
    const title = within(dialog).getByRole("textbox", { name: "Titre de la pull request" }) as HTMLInputElement;
    await within(dialog).findByText(COMMIT.slice(0, 7));
    expect(title.value).toBe("Refuse an expired session at sign-in");
    for (const words of ["2 fichiers non commités ne partiront pas", "aucune tâche n'a fait relire ce commit", "Ce dépôt est public"])
      expect(dialog.textContent).toContain(words);
    expect(publish).not.toHaveBeenCalled();
    expect(await axeViolations()).toEqual([]);
    await user.clear(title);
    await user.type(title, "Install guide{Enter}");
    expect(publish).toHaveBeenCalledWith("local", "demo-lib-docs-readme", "Install guide", COMMIT);

    const link = await page.findByRole("link", { name: /^Pull request\s*#43/ }, { timeout: 20_000 });
    expect(link.getAttribute("href")).toBe("https://github.com/acme/demo-lib/pull/43");
    await expect.poll(() => document.activeElement?.textContent).toBe("Pull request");
    expect(page.queryByRole("button", CREATE)).toBeNull();
  }, 30_000);

  it.each<[string, boolean | null, RegExp | null]>([
    ["warns that the branch changes a workflow", true, /modifie les workflows GitHub/],
    ["says that the workflows were not checked", null, /n'a pas pu vérifier/],
    ["says nothing of workflows left alone", false, null],
  ])("%s, before it is sent", async (_, workflows, words) => {
    const shown = await card(branch({ workflows }));
    await userEvent.setup().click(within(shown).getByRole("button", CREATE));
    const dialog = await page.findByRole("dialog");
    await within(dialog).findByText(COMMIT.slice(0, 7));
    if (words) expect(dialog.textContent).toMatch(words);
    else expect(dialog.textContent).not.toContain("workflows");
  });

  it.each([null, "closed", "merged"] as const)("is left to a task at work, its last one being %s", async (state) => {
    const key = "dev-server-1/demo-site-feat-search";
    const client = fakeClient(state ? { on_github: { [key]: pull(state, "a".repeat(40)) } } : {});
    client.workspacePublication = async () => ({
      step: "verify",
      failure: { code: "publication_moved", subject: null, output: [] },
    });
    mount(client, "#/workspaces/dev-server-1%2Fdemo-site-feat-search");
    expect(await page.findByText(/c'est elle qui publiera ce travail/)).toBeTruthy();
    expect(page.queryByRole("button", CREATE)).toBeNull();
    expect(page.queryByRole("button", { name: "Relire le récapitulatif" })).toBeNull();
  });

  it.each(["done", "failed"] as const)("is offered once its task is %s", async (state) => {
    const tasks = structuredClone(fake.tasks) as FakeData["tasks"];
    const mine = tasks.find((t) => t.task.workspace === "demo-site-feat-search")!;
    mine.task.state = state;
    const place = "#/workspaces/dev-server-1%2Fdemo-site-feat-search";
    mount(fakeClient({ tasks }), place);
    expect(await page.findByRole("button", CREATE)).toBeTruthy();
    expect(page.queryByText(/c'est elle qui publiera/)).toBeNull();

    // Another one took the workspace after it.
    unmountAll();
    const next = structuredClone(mine);
    Object.assign(next.task, { id: "t-next", state: "running" });
    mount(fakeClient({ tasks: [...tasks, next] }), place);
    expect(await page.findByText(/c'est elle qui publiera/)).toBeTruthy();
    expect(page.queryByRole("button", CREATE)).toBeNull();
  });

  it("says when a task it cannot read may be at work", async () => {
    const words = "travaille peut-être dans cet atelier";
    const client = fakeClient();
    const { items } = await client.tasks();
    client.tasks = async () => ({ items, missing: [] });
    expect((await card({}, client)).textContent).not.toContain(words);
    unmountAll();
    client.tasks = async () => ({ items, missing: ["dev-server-2"] });
    const shown = await card({}, client);
    expect(shown.textContent).toContain("Les tâches de dev-server-2");
    expect(shown.textContent).toContain(words);
    expect(within(shown).getByRole("button", CREATE)).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
  });

  it("leaves by GitHub when the permission is missing, the branch being sent", async () => {
    const user = userEvent.setup();
    const shown = await card();
    await user.click(within(shown).getByRole("button", CREATE));
    const title = await page.findByRole("textbox", { name: "Titre de la pull request" });
    await page.findByText(COMMIT.slice(0, 7));
    await user.clear(title);
    await user.type(title, "forbidden{Enter}");
    const alert = await page.findByRole("alert", {}, { timeout: 20_000 });
    expect(alert.textContent).toContain("Pull requests");
    expect(page.getByRole("link", { name: /^Créer sur GitHub/ }).getAttribute("href")).toBe(
      "https://github.com/acme/demo-lib/compare/main...docs/readme?expand=1",
    );
    expect(page.getByRole("button", { name: /^Régler les permissions/ })).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
  }, 30_000);

  it.each<[string, Partial<FakeData>, string]>([
    ["there is no commit", branch({ commits: 0 }), "Rien à proposer"],
    ["it is the default branch", branch({ base: "docs/readme" }), "part d'une autre branche"],
    ["one is open", { on_github: { [KEY]: pull("open") } }, "Spillway ne fusionne jamais"],
    ["one is a draft", { on_github: { [KEY]: pull("draft") } }, "Brouillon"],
    ["one is merged", { on_github: { [KEY]: pull("merged") } }, "l'atelier ne sert plus"],
  ])("is not offered when %s", async (_, data, words) => {
    const shown = await card(data);
    await expect.poll(() => shown.textContent).toContain(words);
    expect(within(shown).queryByRole("button", CREATE)).toBeNull();
  });

  it.each<[string, Partial<FakeData>, string]>([
    ["the last one is closed", { on_github: { [KEY]: pull("closed") } }, "Fermée"],
    ["the branch went on after a merge", { on_github: { [KEY]: pull("merged", "a".repeat(40)) } }, "la branche a changé depuis"],
    ["GitHub said nothing", { on_github: null }, "GitHub n'a pas dit"],
  ])("is offered when %s", async (_, data, words) => {
    const shown = await card(data);
    await expect.poll(() => shown.textContent).toContain(words);
    expect(await within(shown).findByRole("button", CREATE)).toBeTruthy();
    expect(within(shown).queryByRole("button", { name: /Supprimer l'atelier/ })).toBeNull();
  });

  it("once merged, offers to delete the workspace, unless files would be lost", async () => {
    const merged = { on_github: { [KEY]: pull("merged") } };
    expect(within(await card(merged)).getByRole("button", { name: /Supprimer l'atelier/ })).toBeTruthy();
    for (const uncommitted of [2, null]) {
      unmountAll();
      const shown = await card({ ...merged, ...branch({ uncommitted }) });
      expect(within(shown).queryByRole("button", { name: /Supprimer l'atelier/ })).toBeNull();
    }
  });

  it("deletes it only after the core has checked again that nothing would be lost", async () => {
    const user = userEvent.setup();
    const client = fakeClient({ on_github: { [KEY]: pull("merged") } });
    // A commit made since the page was read.
    const down = vi.spyOn(client, "workspaceDownMerged").mockRejectedValue(new CommandFailure("not_all_merged"));
    const unchecked = vi.spyOn(client, "workspaceDown");
    const shown = await card({}, client);
    within(shown).getByRole("button", { name: /Supprimer l'atelier/ }).click();
    const dialog = await page.findByRole("alertdialog");
    expect(down).not.toHaveBeenCalled();
    await user.click(within(dialog).getByRole("button", { name: /Supprimer l'atelier/ }));
    expect(await within(shown).findByText(/Son dernier commit n'est pas celui qui a été fusionné/)).toBeTruthy();
    expect(down).toHaveBeenCalledWith("local", "demo-lib-docs-readme");
    expect(unchecked).not.toHaveBeenCalled();
  });

  it("shows where it is, or what stopped it, when the operator comes back", async () => {
    const client = fakeClient();
    client.workspacePublication = async () => ({
      step: "verify",
      failure: { code: "publication_moved", subject: null, output: ["the branch moved"] },
    });
    mount(client, PAGE);
    expect((await page.findByRole("alert")).textContent).toContain("depuis l'ouverture du récapitulatif");
    await userEvent.setup().click(page.getByRole("button", { name: "Relire le récapitulatif" }));
    expect(await page.findByRole("dialog")).toBeTruthy();
  });

  it("forgets what stopped it once a pull request is open", async () => {
    const client = fakeClient({ on_github: { [KEY]: pull("open") } });
    client.workspacePublication = async () => ({
      step: "pull_request",
      failure: { code: "github_forbidden", subject: null, output: [] },
    });
    const shown = await card({}, client);
    expect(shown.textContent).toContain("Ouverte");
    expect(page.queryByRole("alert")).toBeNull();
  });

  it("shows in the list of a project, by a word", async () => {
    mount(fakeClient({ on_github: { "local/demo-site-fix-login": pull("draft") } }), "#/projects/demo-site");
    const link = await page.findByRole("link", { name: /^Pull request\s*#36/ });
    const row = link.closest("tr")!;
    expect(row.textContent).toContain("Brouillon");
    expect(link.getAttribute("href")).toBe("https://github.com/acme/demo-site/pull/36");
    expect(await axeViolations()).toEqual([]);
  });
});
