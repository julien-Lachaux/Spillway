import { screen as page, waitFor, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient, type FakeData } from "../src/data/client";
import { CommandFailure } from "../src/failure";
import { axeViolations } from "./axe";
import { choose, mount, unmountAll } from "./mount";

afterEach(unmountAll);

const linked = (data: Partial<FakeData> = {}) => fakeClient({ github: "octo-example", ...data });
const section = () => page.findByRole("region", { name: "Revues exigées" });
const open = async (user: ReturnType<typeof userEvent.setup>) => {
  await user.click(await page.findByRole("button", { name: "Choisir les jobs des deux revues" }));
  return page.findByRole("dialog", { name: "Choisir les deux revues" });
};
const submit = (dialog: HTMLElement) => within(dialog).getByRole("button", { name: "Ouvrir une pull request" });

describe("the two required reviews", () => {
  it("says which ones the CI does not have", async () => {
    mount(linked(), "#/projects/demo-site");
    await waitFor(async () => expect(within(await section()).getAllByText("introuvable dans la CI")).toHaveLength(2));
    expect((await section()).querySelectorAll('.sign[data-level="warning"]')).toHaveLength(2);
    expect(await axeViolations()).toEqual([]);
    unmountAll();
    mount(linked(), "#/projects/demo-api");
    await within(await section()).findByText("spillway/review-security");
    expect((await section()).querySelector(".sign")).toBeNull();
  });

  it("does not call a job absent when a file could not be read", async () => {
    mount(linked(), "#/projects/demo-lib");
    const shown = await section();
    await within(shown).findByText("Review / code");
    expect(within(shown).getAllByText(/non vérifié/)).toHaveLength(1);
  });

  it("offers the jobs, and says why the others cannot be chosen", async () => {
    const user = userEvent.setup();
    const client = linked();
    const change = vi.spyOn(client, "changeReviews");
    mount(client, "#/projects/demo-site");
    const dialog = await open(user);
    const code = await within(dialog).findByRole("combobox", { name: "Revue de la pull request" });
    const security = within(dialog).getByRole("combobox", { name: "Revue de sécurité" });
    // What the project requires is not in the CI: nothing is chosen for the operator.
    expect(code.textContent).toContain("Choisir un job");
    expect(submit(dialog).getAttribute("aria-disabled")).toBe("true");
    await user.click(code);
    const off = page.getAllByRole("option").filter((o) => o.getAttribute("aria-disabled") === "true");
    expect(off.map((o) => o.firstElementChild!.textContent)).toEqual([
      "Choisir un job",
      "test (${{ matrix.node }}) · ci.yml (nom variable)",
      "Dependency audit · nightly.yml (pas lancé sur les pull requests)",
      "Docs links · docs.yml (pas lancé sur toutes les pull requests)",
      "lint · ci.yml et docs.yml (nom présent deux fois)",
    ]);
    await user.click(page.getByRole("option", { name: /^Code review/ }));
    await user.click(submit(dialog));
    expect(change).not.toHaveBeenCalled();
    await user.click(security);
    expect(page.getByRole("option", { name: /déjà choisi pour l'autre revue/ }).textContent).toContain("Code review");
    await user.click(page.getByRole("option", { name: /^Security review/ }));
    expect(await axeViolations()).toEqual([]);

    await user.click(submit(dialog));
    await page.findByText("Pull request #43 ouverte.");
    expect(change).toHaveBeenCalledWith("acme/demo-site", "Code review", "Security review");
    const shown = await section();
    expect(shown.textContent).toContain("Changement en attente : PR #43");
    expect(shown.textContent).toContain("Revue de la pull request : Code review. Revue de sécurité : Security review.");
    expect(within(shown).getByRole("link", { name: "Ouvrir la PR" }).getAttribute("href")).toBe("https://github.com/acme/demo-site/pull/43");
    await waitFor(() => expect(document.activeElement).toBe(within(shown).getByRole("heading")));
    // Another one is not asked for while it waits.
    const again = within(shown).getByRole("button", { name: "Choisir les jobs des deux revues" });
    expect(document.getElementById(again.getAttribute("aria-describedby")!)!.textContent).toBe("La PR #43 attend déjà sa relecture.");
    await user.click(again);
    expect(page.queryByRole("dialog")).toBeNull();
    expect(await axeViolations()).toEqual([]);
  });

  it("asks for nothing when nothing changes", async () => {
    const user = userEvent.setup();
    mount(linked(), "#/projects/demo-api");
    const dialog = await open(user);
    const code = await within(dialog).findByRole("combobox", { name: "Revue de la pull request" });
    expect(code.textContent).toContain("spillway/review-code · review.yml");
    expect(submit(dialog).getAttribute("aria-disabled")).toBe("true");
    await choose(user, code, /^build/);
    expect(submit(dialog).getAttribute("aria-disabled")).toBe("false");
  });

  it("says what to add to a CI without any job, and reads it again", async () => {
    const user = userEvent.setup();
    const client = linked();
    mount(client, "#/projects/tools%2Fdemo-cli");
    const dialog = await open(user);
    await within(dialog).findByText("La CI n'a encore aucun job à proposer");
    expect(dialog.textContent).toContain("Nommez ces deux jobs spillway/review-code et spillway/review-security");
    const read = vi.spyOn(client, "requiredReviews");
    await user.click(within(dialog).getByRole("button", { name: "Relire la CI" }));
    expect(read).toHaveBeenCalledWith("acme/demo-cli");
    expect(await axeViolations()).toEqual([]);
  });

  it("names the files whose jobs are missing", async () => {
    const user = userEvent.setup();
    mount(linked(), "#/projects/demo-lib");
    await within(await open(user)).findByText("Fichiers non lus, leurs jobs manquent ici : release.yml.");
  });

  it("keeps the choice when GitHub does not answer, then tries again", async () => {
    const user = userEvent.setup();
    const client = linked();
    const answer = client.requiredReviews;
    client.requiredReviews = () => Promise.reject(new CommandFailure("failed", "timed out"));
    mount(client, "#/projects/demo-api");
    const shown = await section();
    await within(shown).findByText("GitHub est injoignable");
    client.requiredReviews = answer;
    await user.click(within(shown).getByRole("button", { name: "Réessayer de lire la CI" }));
    await within(shown).findByText("spillway/review-code");

    client.requiredReviews = () => Promise.reject(new CommandFailure("failed", "timed out"));
    const dialog = await open(user);
    await within(dialog).findByText("GitHub est injoignable");
    expect(within(dialog).queryByRole("combobox")).toBeNull();
    client.requiredReviews = answer;
    await user.click(within(dialog).getByRole("button", { name: "Réessayer" }));
    await within(dialog).findAllByRole("combobox");
  });

  it("does not call GitHub unreachable when it refuses", async () => {
    const client = linked();
    client.requiredReviews = () => Promise.reject(new CommandFailure("no_access"));
    mount(client, "#/projects/demo-api");
    const shown = await section();
    await within(shown).findByText(/^GitHub ne montre pas ce dépôt/);
    expect(shown.textContent).not.toContain("injoignable");
  });

  it("shows a refusal in the dialog, that stays open", async () => {
    const user = userEvent.setup();
    const client = linked();
    client.changeReviews = () => Promise.reject(new CommandFailure("change_pending", "", "#12"));
    mount(client, "#/projects/demo-api");
    const dialog = await open(user);
    await choose(user, await within(dialog).findByRole("combobox", { name: "Revue de sécurité" }), /^build/);
    await user.click(submit(dialog));
    expect((await within(dialog).findByRole("alert")).textContent).toContain("(#12)");
  });
});
