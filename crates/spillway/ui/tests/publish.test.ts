import userEvent from "@testing-library/user-event";
import { screen as page, within } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient, publicationStops } from "../src/data/client";
import fake from "../src/data/fake.json";
import type { EnvironmentSnapshot, Task, TrackedTask } from "../src/data/types";
import { CommandFailure } from "../src/failure";
import { phaseOf } from "../src/model";
import { explainStop, pullRequestUrl, taskBadge } from "../src/publication";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

const here = "#/tasks/local%2Ft-6";
const tracked = fake.tasks.find((t) => t.task.id === "t-6") as unknown as TrackedTask;

/** The fake data where the task has this pull request. */
const withPullRequest = (state: string) => {
  const tasks = structuredClone(fake.tasks) as unknown as TrackedTask[];
  tasks.find((t) => t.task.id === "t-6")!.task.pull_request = { number: 42, title: "Empty cart", state };
  return { tasks } as never;
};

async function publish(user: ReturnType<typeof userEvent.setup>, title: string) {
  await user.click(await page.findByRole("button", { name: "Publier…" }));
  const dialog = await page.findByRole("dialog");
  await within(dialog).findByText("acme/demo-site");
  const field = within(dialog).getByLabelText("Titre de la pull request");
  await user.clear(field);
  if (title) await user.type(field, title);
  await user.click(within(dialog).getByRole("button", { name: "Publier" }));
  return dialog;
}

describe("where a publication stands", () => {
  const task = (change: Partial<Task>) => ({ ...tracked.task, ...change });
  const pull = (state: string) => ({ number: 42, title: "t", state });

  it("follows the review and the pull request", () => {
    expect(phaseOf(task({}))).toBe("ready");
    expect(phaseOf(task({ pull_request: pull("open") }))).toBe("open");
    expect(phaseOf(task({ pull_request: pull("closed") }))).toBe("closed");
    expect(phaseOf(task({ waiting_reason: "reviewer" }))).toBeNull();
    expect(phaseOf(task({ state: "done", waiting_reason: null, pull_request: pull("merged") }))).toBeNull();
    expect(taskBadge(task({}))).toEqual({ label: "À publier", look: "review" });
    expect(taskBadge(task({ pull_request: pull("open") })).label).toBe("PR ouverte");
    expect(taskBadge(task({ state: "running", waiting_reason: null })).label).toBe("En cours");
  });

  it("links to GitHub only, from a remote that names a repository", () => {
    const one = { orchestrator: "local", task: task({ pull_request: pull("open"), environment: "local" }) };
    const of = (remote: string) =>
      pullRequestUrl(one, [{ name: "local", repositories: [{ project: "g/demo-site", remote }] }] as unknown as EnvironmentSnapshot[]);
    expect(of("github/acme/demo-site")).toBe("https://github.com/acme/demo-site/pull/42");
    for (const remote of ["gitlab/acme/demo-site", "github/acme", "github/a/b/c", "github/../x", "github/a/b?c"]) {
      expect(of(remote)).toBeNull();
    }
  });

  it("says whether something was sent, and what to do next", () => {
    const stopped = (step: "push" | "pull_request", code: string) =>
      explainStop({ step, failure: { code, subject: null, output: ["said"] } })!;
    expect(stopped("push", "github_unreachable")).toEqual({
      text: "GitHub est injoignable. Rien n'a été envoyé.",
      next: "retry",
      output: null,
    });
    expect(stopped("pull_request", "github_unreachable").text).toContain("La branche est sur GitHub");
    expect(stopped("push", "publication_check_failed")).toMatchObject({ next: "review", output: { lines: ["said"] } });
    // The workstation is at fault, not the work.
    expect(stopped("push", "publication_check_unavailable")).toMatchObject({ next: "retry", output: { lines: ["said"] } });
    expect(stopped("push", "git_key_refused").text).toContain("clé SSH");
    expect(stopped("push", "something_new")).toMatchObject({ next: "retry", output: { lines: ["said"] } });
    expect(explainStop({ step: "push", failure: null })).toBeNull();
  });
});

describe("publishing a reviewed task", () => {
  it("shows what leaves, sends it under the chosen title and leads to the pull request", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const sent = vi.spyOn(client, "publishTask");
    const screen = mount(client, here);
    expect(await screen.findByText("Travail relu et accepté")).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
    const dialog = await publish(user, "");
    // Without a title nothing leaves, and the field is where to go.
    expect(within(dialog).getByRole("alert").textContent).toBe("Donnez un titre à la pull request.");
    const field = within(dialog).getByLabelText("Titre de la pull request");
    expect(document.activeElement).toBe(field);
    expect(dialog.textContent).toContain("3 commits, 2 fichiers (+86 −12)");
    expect(dialog.textContent).toContain("Ce dépôt est public");
    expect(await axeViolations()).toEqual([]);
    expect(sent).not.toHaveBeenCalled();
    await user.type(field, "Empty cart{Enter}");
    const running = await screen.findByRole("heading", { name: "Publication en cours" });
    await expect.poll(() => document.activeElement).toBe(running);
    const opened = await screen.findByRole("heading", { name: "Pull request #42 ouverte" }, { timeout: 3000 });
    await expect.poll(() => document.activeElement).toBe(opened);
    expect(sent).toHaveBeenCalledWith("local", "t-6", "Empty cart", "4f2c9ab0".repeat(5));
    const link = screen.getByRole("link", { name: "Ouvrir la pull request" });
    expect(link.getAttribute("href")).toBe("https://github.com/acme/demo-site/pull/42");
    expect((await client.attention()).some((i) => i.type === "task-publish")).toBe(false);
    expect(await axeViolations()).toEqual([]);
  });

  it("asks another review when the work itself is in question", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const screen = mount(client, here);
    await publish(user, "check");
    const again = await screen.findByRole("button", { name: "Demander une nouvelle relecture" }, { timeout: 3000 });
    await expect.poll(() => document.activeElement).toBe(again);
    expect(screen.getByRole("region", { name: "Sortie du contrôle" }).textContent).toContain("managed_file_modified");
    expect(screen.getByRole("alert").textContent).toContain("Rien n'a été envoyé.");
    expect(await axeViolations()).toEqual([]);
    await user.click(again);
    expect(await screen.findByText(/Nouvelle relecture demandée/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Publier…" })).toBeNull();
  });

  it("tries again with the same title", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const screen = mount(client, here);
    await publish(user, "offline");
    const retry = await screen.findByRole("button", { name: "Réessayer" }, { timeout: 3000 });
    const sent = vi.spyOn(client, "publishTask").mockResolvedValue(42);
    await user.click(retry);
    expect(sent).toHaveBeenCalledWith("local", "t-6", "offline", "4f2c9ab0".repeat(5));
    expect(await screen.findByText("Pull request #42 ouverte.")).toBeTruthy();
  });

  it("shows the summary again when another commit was reviewed", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), here);
    await publish(user, "outdated");
    await user.click(await screen.findByRole("button", { name: "Relire le récapitulatif" }, { timeout: 3000 }));
    expect(await within(await page.findByRole("dialog")).findByText("4f2c9ab")).toBeTruthy();
  });

  it("asks for the passphrase of the key, then goes on", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const opened = vi.spyOn(client, "openWorkstationKey").mockResolvedValue();
    const screen = mount(client, here);
    await publish(user, "locked");
    const open = await screen.findByRole("button", { name: "Saisir la phrase secrète" }, { timeout: 3000 });
    await expect.poll(() => document.activeElement).toBe(open);
    const sent = vi.spyOn(client, "publishTask").mockResolvedValue(42);
    await user.click(open);
    const field = await page.findByLabelText("Phrase secrète de la clé");
    expect(await axeViolations()).toEqual([]);
    await user.type(field, "correct horse battery{Enter}");
    expect(await screen.findByText("Pull request #42 ouverte.")).toBeTruthy();
    expect(opened.mock.calls).toEqual([["correct horse battery"]]);
    expect(sent).toHaveBeenCalledWith("local", "t-6", "locked", "4f2c9ab0".repeat(5));
  });

  it("shows a refusal that came before the first step", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    client.publishTask = () => Promise.reject(new CommandFailure("incompatible_contract", "update"));
    const screen = mount(client, here);
    await publish(user, "t");
    expect((await screen.findByRole("alert")).textContent).toContain("n'ont pas de version commune");
  });

  it("takes up a publication started before, and what stopped it", async () => {
    const client = fakeClient();
    client.publication = vi
      .fn()
      .mockResolvedValueOnce({ step: "push", failure: null })
      .mockResolvedValue(publicationStops.forbidden);
    const screen = mount(client, here);
    expect(await screen.findByRole("heading", { name: "Publication en cours" })).toBeTruthy();
    expect(await screen.findByText(/n'a pas la permission/, {}, { timeout: 3000 })).toBeTruthy();
    // This screen never showed what would be sent: the summary comes before another try.
    const sent = vi.spyOn(client, "publishTask");
    await userEvent.click(screen.getByRole("button", { name: "Réessayer" }));
    expect(await page.findByRole("dialog")).toBeTruthy();
    expect(sent).not.toHaveBeenCalled();
  });

  it("says that no signature can be checked here, and still publishes", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const recap = await client.publicationRecap("local", "t-6");
    client.publicationRecap = async () => ({ ...recap, release_key: false });
    const screen = mount(client, here);
    await user.click(await page.findByRole("button", { name: "Publier…" }));
    const dialog = await page.findByRole("dialog");
    expect(await within(dialog).findByText(/n'a pas la clé de publication/)).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
    await user.click(within(dialog).getByRole("button", { name: "Publier" }));
    expect(await screen.findByRole("heading", { name: /^Pull request #42/ }, { timeout: 3000 })).toBeTruthy();
  });

  it("does not offer to send what cannot be shown", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    client.publicationRecap = () => Promise.reject(new CommandFailure("not_on_github"));
    const sent = vi.spyOn(client, "publishTask");
    mount(client, here);
    await user.click(await page.findByRole("button", { name: "Publier…" }));
    const dialog = await page.findByRole("dialog");
    expect(await within(dialog).findByRole("alert")).toBeTruthy();
    await user.click(within(dialog).getByRole("button", { name: "Publier" }));
    expect(sent).not.toHaveBeenCalled();
  });
});

describe("the pull request", () => {
  it("is asked about once at the opening, then on demand", async () => {
    const user = userEvent.setup();
    const client = fakeClient(withPullRequest("open"));
    const asked = vi.spyOn(client, "syncTask");
    const screen = mount(client, here);
    const check = await screen.findByRole("button", { name: "Vérifier maintenant" });
    await expect.poll(() => asked.mock.calls.length).toBe(1);
    await user.click(check);
    expect(await screen.findByText(/^Vérifiée à .* : toujours ouverte\.$/)).toBeTruthy();
    expect(asked).toHaveBeenCalledTimes(2);
  });

  it("ends the task once merged", async () => {
    const user = userEvent.setup();
    const client = fakeClient(withPullRequest("open"));
    const screen = mount(client, here);
    const check = await screen.findByRole("button", { name: "Vérifier maintenant" });
    client.syncTask = async () => {
      await client.finishTask("local", "t-6");
      return { number: 42, state: "merged" };
    };
    await user.click(check);
    expect(await screen.findByText("Pull request #42 fusionnée : la tâche est terminée.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Vérifier maintenant" })).toBeNull();
  });

  it("closed without merge leaves the choice to the operator", async () => {
    const user = userEvent.setup();
    const client = fakeClient(withPullRequest("closed"));
    const screen = mount(client, here);
    expect(await screen.findByRole("heading", { name: "Pull request #42 fermée sans fusion" })).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Marquer comme terminée" }));
    expect(await screen.findByText("Tâche terminée.")).toBeTruthy();
  });
});
