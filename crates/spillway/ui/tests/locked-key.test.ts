// The SSH key of the workstation is locked when a change of the definition is pushed: its
// passphrase is asked there, and what was asked goes on.
import { screen as page, waitFor, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient, type FakeData } from "../src/data/client";
import { CommandFailure } from "../src/failure";
import { axeViolations } from "./axe";
import { choose, mount, unmountAll } from "./mount";

afterEach(unmountAll);

type User = ReturnType<typeof userEvent.setup>;
const REPOSITORY = "acme/demo-lib";
const linked = (data: Partial<FakeData> = {}) => fakeClient({ github: "octo-example", ...data });
const ask = () => page.findByRole("button", { name: "Saisir la phrase secrète" });

async function giveIt(user: User, phrase: string): Promise<HTMLElement> {
  await user.click(await ask());
  const dialog = await page.findByRole("dialog", { name: "Ouvrir la clé SSH de ce poste" });
  expect(dialog.textContent).toContain("/home/me/.ssh/id_ed25519");
  await user.type(within(dialog).getByLabelText("Phrase secrète de la clé"), `${phrase}{Enter}`);
  return dialog;
}

async function chooseSandbox(user: User): Promise<HTMLElement> {
  const change = await page.findByRole("button", { name: "Changer le mode des agents" });
  await waitFor(() => expect(change.getAttribute("aria-disabled")).toBe("false"));
  await user.click(change);
  const dialog = await page.findByRole("dialog", { name: "Mode des agents de demo-lib" });
  await user.click(within(dialog).getByRole("radio", { name: /Sandbox/ }));
  await user.click(within(dialog).getByRole("button", { name: "Ouvrir la pull request" }));
  return dialog;
}

describe("the passphrase of the workstation key, at a push", () => {
  it("is asked for the mode of the agents, a wrong one again, then the change is sent", async () => {
    const user = userEvent.setup();
    const client = linked();
    const sent = vi.spyOn(client, "changeAgentMode");
    const opened = vi.spyOn(client, "openWorkstationKey");
    mount(client, "#/projects/demo-lib");
    await chooseSandbox(user);
    await expect.poll(() => document.activeElement?.textContent).toBe("Saisir la phrase secrète");
    expect(await axeViolations()).toEqual([]);
    const dialog = await giveIt(user, "wrong");
    await within(dialog).findByRole("alert");
    expect(sent).toHaveBeenCalledOnce();
    expect(await axeViolations()).toEqual([]);
    await user.type(within(dialog).getByLabelText("Phrase secrète de la clé"), "correct horse battery{Enter}");
    await page.findByText(/^Pull request n° \d+ en attente de revue$/);
    expect(page.queryByRole("dialog")).toBeNull();
    expect(opened.mock.calls).toEqual([["wrong"], ["correct horse battery"]]);
    expect(sent.mock.calls).toEqual([
      [REPOSITORY, "sandbox", null],
      [REPOSITORY, "sandbox", null],
    ]);
  });

  it("can be given later: the choice stays, and the focus comes back", async () => {
    const user = userEvent.setup();
    const client = linked();
    const sent = vi.spyOn(client, "changeAgentMode");
    mount(client, "#/projects/demo-lib");
    const dialog = await chooseSandbox(user);
    await user.click(await ask());
    await user.click(await within(await page.findByRole("dialog", { name: /clé SSH/ })).findByRole("button", { name: "Annuler" }));
    await expect.poll(() => document.activeElement?.textContent).toBe("Saisir la phrase secrète");
    expect(within(dialog).getByRole<HTMLInputElement>("radio", { name: /Sandbox/ }).checked).toBe(true);
    expect(sent).toHaveBeenCalledOnce();
  });

  it("is asked for the two reviews", async () => {
    const user = userEvent.setup();
    const client = linked();
    const sent = vi
      .spyOn(client, "changeReviews")
      .mockRejectedValueOnce(new CommandFailure("git_key_locked", "its passphrase is needed", "/home/me/.ssh/id_ed25519"));
    mount(client, "#/projects/demo-api");
    await user.click(await page.findByRole("button", { name: "Choisir les jobs des deux revues" }));
    const dialog = await page.findByRole("dialog", { name: "Choisir les deux revues" });
    await choose(user, await within(dialog).findByRole("combobox", { name: "Revue de la pull request" }), /^build/);
    await user.click(within(dialog).getByRole("button", { name: "Ouvrir une pull request" }));
    await giveIt(user, "correct horse battery");
    await page.findByText("Pull request #43 ouverte.");
    expect(sent).toHaveBeenCalledTimes(2);
    expect(sent.mock.calls[1]).toEqual(sent.mock.calls[0]);
  });

  it("is asked at the end of a brief that completes a definition", async () => {
    const user = userEvent.setup();
    const tree = { schema_version: 1, project: { name: "demo-lib" }, languages: ["C"], open_questions: [{ question: "Hors connexion ?" }] };
    const client = linked({ definitions: { [REPOSITORY]: { tree, pending: null } } });
    const sent = vi.spyOn(client, "proposeBrief");
    mount(client, "#/brief/acme%2Fdemo-lib");
    await user.type((await page.findAllByLabelText("Votre réponse"))[0]!, "Oui");
    await user.click(page.getByRole("button", { name: "Continuer" }));
    await user.click(await page.findByRole("button", { name: "Ouvrir la pull request" }));
    await giveIt(user, "correct horse battery");
    expect(await page.findByText("Pull request ouverte : relisez la définition sur GitHub.")).toBeTruthy();
    expect(sent).toHaveBeenCalledTimes(2);
  });
});
