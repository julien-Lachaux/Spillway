import { screen as page, waitFor, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient, type FakeData } from "../src/data/client";
import { CommandFailure } from "../src/failure";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

const linked = (data: Partial<FakeData> = {}) => fakeClient({ github: "octo-example", ...data });
const described = (element: Element) =>
  (element.getAttribute("aria-describedby") ?? "").split(" ").map((id) => document.getElementById(id)?.textContent ?? "").join(" ");

/** The dialog of this button of the page, once GitHub is read. */
async function open(user: ReturnType<typeof userEvent.setup>, name: string) {
  const button = await page.findByRole("button", { name });
  await waitFor(() => expect(button.getAttribute("aria-disabled")).not.toBe("true"));
  await user.click(button);
  const dialog = await page.findByRole("dialog");
  return { button, dialog, submit: within(dialog).getByRole("button", { name: "Ouvrir la pull request" }) };
}
const closed = () => waitFor(() => expect(page.queryByRole("dialog")).toBeNull());

describe("the active agents of a project", () => {
  it("says what is lost before it asks, and goes back to the choice of Spillway", async () => {
    const user = userEvent.setup();
    mount(linked(), "#/projects/demo-site");
    const { button, dialog, submit } = await open(user, "Choisir les agents actifs");
    const box = (name: string) => within(dialog).getByRole<HTMLInputElement>("checkbox", { name });
    expect(within(dialog).getAllByRole("checkbox")).toHaveLength(12);
    expect(submit.getAttribute("aria-disabled")).toBe("true");
    expect(described(submit)).toContain("Aucun changement");

    await user.click(box("Relecteur sécurité"));
    expect(described(box("Relecteur sécurité"))).toContain("sans relecture de sécurité");
    // Only the rule that is on: another one of the project targets another agent.
    expect(described(box("Relecteur sécurité"))).toContain("ne démarrera plus : Analyse de sécurité à chaque push.");
    expect(dialog.textContent).not.toContain("Aucun agent ne relira plus");
    await user.click(box("Relecteur de code"));
    expect(dialog.textContent).toContain("Aucun agent ne relira plus");
    expect(dialog.textContent).toContain("Désactivés : Relecteur de code, Relecteur sécurité.");
    expect(await axeViolations()).toEqual([]);

    await user.click(within(dialog).getByRole("button", { name: "Revenir au choix de Spillway" }));
    expect(box("Relecteur sécurité").checked).toBe(true);
    expect(submit.getAttribute("aria-disabled")).toBe("true");
    await user.keyboard("{Escape}");
    await closed();
    expect(document.activeElement).toBe(button);
  });

  it("opens one pull request for all of them, then waits for its review", async () => {
    const user = userEvent.setup();
    const client = linked();
    const send = vi.spyOn(client, "changeAgents");
    mount(client, "#/projects/demo-site");
    const { button, dialog, submit } = await open(user, "Choisir les agents actifs");
    await user.click(within(dialog).getByRole("checkbox", { name: "Testeur front" }));
    await user.click(submit);
    await closed();
    expect(send).toHaveBeenCalledOnce();
    // Not the others: another change may have been merged since they were read.
    expect(send.mock.calls[0]![1]).toEqual({ "qa-front": false });
    await page.findByText("Pull request n° 51 en attente de revue");
    expect(button.getAttribute("aria-disabled")).toBe("true");
    expect(described(button)).toContain("attend sa revue");
    await user.click(button);
    expect(page.queryByRole("dialog")).toBeNull();
    // Once merged or closed, it is read again.
    const read = client.agentSettings.bind(client);
    client.agentSettings = async (of) => ({ ...(await read(of)), pending: null });
    await user.click(page.getByRole("button", { name: "Vérifier à nouveau les pull requests des agents" }));
    await waitFor(() => expect(button.getAttribute("aria-disabled")).toBe("false"));
  });

  it("reads GitHub again when the operator refreshes, without touching an open choice", async () => {
    const user = userEvent.setup();
    const client = linked();
    const send = vi.spyOn(client, "changeAgents");
    const read = client.agentSettings.bind(client);
    const settings = vi.spyOn(client, "agentSettings");
    mount(client, "#/projects/demo-site");
    const { dialog, submit } = await open(user, "Choisir les agents actifs");
    expect(settings).toHaveBeenCalledOnce();
    // Merged by someone else meanwhile.
    settings.mockImplementation(async (of) => {
      const now = await read(of);
      return { ...now, agents: now.agents.map((a) => (a.key === "qa-back" ? { ...a, active: false } : a)) };
    });
    page.getByRole("button", { name: "Actualiser", hidden: true }).click();
    await waitFor(() => expect(settings).toHaveBeenCalledTimes(2));
    expect(within(dialog).getByRole<HTMLInputElement>("checkbox", { name: "Testeur back" }).checked).toBe(true);
    await user.click(within(dialog).getByRole("checkbox", { name: "Testeur front" }));
    expect(dialog.textContent).toContain("Désactivés : Testeur front.");
    await user.click(submit);
    await closed();
    expect(send.mock.calls[0]![1]).toEqual({ "qa-front": false });
  });

  it("marks what the project chose, and keeps a refusal in the dialog", async () => {
    const user = userEvent.setup();
    const client = linked();
    client.changeAgents = async () => Promise.reject(new CommandFailure("change_pending", "", "#8"));
    mount(client, "#/projects/demo-api");
    const { dialog, submit } = await open(user, "Choisir les agents actifs");
    const release = within(dialog).getByRole<HTMLInputElement>("checkbox", { name: "Relecteur de version" });
    expect(release.checked).toBe(false);
    expect(described(release)).toContain("Choix du projet. Spillway l'aurait activé.");
    await user.click(release);
    expect(dialog.textContent).toContain("Activés : Relecteur de version.");
    await user.click(submit);
    await within(dialog).findByText(/#8/);
    expect(release.checked).toBe(true);
  });

  it("says where the definitions are, and that an upgrade moves them", async () => {
    mount(linked({ formerAgents: true }), "#/projects/demo-site");
    await page.findByText(/encore dans .claude\/agents/);
    expect(page.getByText(".claude/agents/spillway-fixer.md")).toBeTruthy();
    unmountAll();
    mount(linked(), "#/projects/demo-site");
    await page.findByText(".spillway/agents/fixer.md");
    expect(page.queryByText(/encore dans .claude\/agents/)).toBeNull();
  });

  it("says why nothing can be changed without GitHub", async () => {
    mount(fakeClient(), "#/projects/demo-site");
    const button = await page.findByRole("button", { name: "Choisir les agents actifs" });
    await waitFor(() => expect(described(button)).toContain("tant que GitHub n'est pas lu"));
    expect((await page.findByRole("button", { name: "Personnaliser : Correcteur" })).getAttribute("aria-disabled")).toBe("true");
  });
});

describe("the instructions of an agent", () => {
  const textarea = (dialog: HTMLElement) => within(dialog).getByRole<HTMLTextAreaElement>("textbox", { name: "Consignes du projet" });

  it("shows both texts, changes only the project's, and gives the focus back to its row", async () => {
    const user = userEvent.setup();
    const client = linked();
    const send = vi.spyOn(client, "changeAgentText");
    mount(client, "#/projects/demo-site");
    const { button, dialog, submit } = await open(user, "Personnaliser : Correcteur");
    const field = await within(dialog).findByRole("textbox");
    await waitFor(() => expect(document.activeElement).toBe(field));
    const given = within(dialog).getByRole("region", { name: "Texte de Spillway (non modifiable)" });
    expect(given.textContent).toContain("name: spillway-fixer");
    expect(given.getAttribute("lang")).toBe("en");
    expect(submit.getAttribute("aria-disabled")).toBe("true");
    expect(await axeViolations()).toEqual([]);
    await user.type(field, "- One rule.");
    await user.click(submit);
    await closed();
    expect(send).toHaveBeenCalledWith("acme/demo-site", "fixer", null, "- One rule.");
    await page.findByText("Consignes : Correcteur.", { exact: false });
    await waitFor(() => expect(document.activeElement).toBe(button));
    expect(button.getAttribute("aria-disabled")).toBe("true");
    expect(described(button)).toContain("En attente de revue, pull request n° 51");
    // The others go on.
    expect(page.getByRole("button", { name: "Personnaliser : Architecte" }).getAttribute("aria-disabled")).not.toBe("true");
  });

  it("goes back to the text of Spillway by a deletion", async () => {
    const user = userEvent.setup();
    const client = linked();
    const send = vi.spyOn(client, "changeAgentText");
    mount(client, "#/projects/demo-site");
    expect(await page.findByText("Personnalisé")).toBeTruthy();
    const { dialog, submit } = await open(user, "Personnaliser : Développeur front");
    await waitFor(() => expect(textarea(dialog).value).toContain("src/ui/"));
    await user.click(within(dialog).getByRole("button", { name: "Revenir au texte d'origine" }));
    expect(textarea(dialog).value).toBe("");
    expect(described(submit)).toContain("Vos consignes seront supprimées");
    await user.click(submit);
    await closed();
    expect(send).toHaveBeenCalledWith("acme/demo-site", "dev-front", expect.stringContaining("src/ui/"), null);
  });

  it("refuses a text too long, and says the line of a secret", async () => {
    const user = userEvent.setup();
    const client = linked();
    client.changeAgentText = async () => Promise.reject(new CommandFailure("overlay_secret", "", "2"));
    mount(client, "#/projects/demo-site");
    const { dialog, submit } = await open(user, "Personnaliser : Correcteur");
    const field = await within(dialog).findByRole("textbox");
    await user.click(field);
    await user.paste("é".repeat(16 * 1024 + 1));
    expect(field.getAttribute("aria-invalid")).toBe("true");
    expect(submit.getAttribute("aria-disabled")).toBe("true");
    await user.clear(field);
    await user.paste("- ok\nTOKEN=made-up");
    await user.click(submit);
    await within(dialog).findByText(/La ligne 2 ressemble à un secret/);
  });

  it("does not change instructions that the project keeps elsewhere", async () => {
    const user = userEvent.setup();
    mount(linked({ agentTexts: { fixer: { elsewhere: true, project_path: "docs/fixer.md", provided: null } } }), "#/projects/demo-site");
    const { dialog, submit } = await open(user, "Personnaliser : Correcteur");
    await within(dialog).findByText("docs/fixer.md");
    expect(within(dialog).queryByRole("textbox")).toBeNull();
    expect(dialog.textContent).toContain("spillway-project sync");
    expect(submit.getAttribute("aria-disabled")).toBe("true");
  });
});
