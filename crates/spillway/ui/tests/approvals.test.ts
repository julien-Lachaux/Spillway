import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { codeOf, explain } from "../src/approvals";
import { fakeClient, type DataClient } from "../src/data/client";
import fake from "../src/data/fake.json";
import type { Orchestrator, ProjectRules, ToApprove } from "../src/data/types";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

const down = "workspace.down · demo-site";
const all = { name: "Approuver les 2 commandes…" };
const items = () => structuredClone(fake.approvals) as unknown as ToApprove[];

async function open(client: DataClient = fakeClient()) {
  const screen = mount(client, "#/approvals");
  await screen.findByText(/Votre accord couvre la commande/);
  await vi.waitFor(() => expect(screen.queryByText(/Lecture des commandes/)).toBeNull());
  return screen;
}
const field = () => page.findByLabelText<HTMLInputElement>("Phrase secrète de la clé opérateur");

describe("the commands to approve", () => {
  it("shows each command, its files, and what changed, in words too", async () => {
    const screen = await open();
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Commandes à approuver");
    const card = within(screen.getByRole("region", { name: down }));
    expect(card.getByRole("link", { name: "demo-site-feat-search" }).getAttribute("href")).toBe(
      "#/workspaces/dev-server-1%2Fdemo-site-feat-search",
    );
    const lines = card.getByRole("region", { name: "Ce qui a changé dans .spillway/down" });
    expect(lines.getAttribute("tabindex")).toBe("0");
    expect(lines.textContent).toContain('Ajouté : + rm -rf "$HOME/.cache/demo-site"');
    expect(lines.textContent).toContain("4 lignes inchangées");
    const up = within(screen.getByRole("region", { name: "workspace.up · demo-lib" }));
    expect(up.getByText("podman compose up --detach")).toBeTruthy();
    expect(up.getByText("inchangé")).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
  });

  it("shows the text of a file as text", async () => {
    const [one] = items();
    one!.files[0]!.lines = [{ kind: "added", text: "<img src=x onerror=alert(1)><b>bold</b>" }];
    const screen = await open(fakeClient({ approvals: [one!] }));
    expect(screen.getByText(/<b>bold<\/b>/)).toBeTruthy();
    expect(document.querySelector(".diff img, .diff b")).toBeNull();
  });

  it("asks the passphrase once for the batch, sends what was shown, and forgets it", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const approve = vi.spyOn(client, "approve");
    const screen = await open(client);
    await user.click(screen.getByRole("button", all));
    const input = await field();
    expect(input.type).toBe("password");
    expect(input.autocomplete).toBe("off");
    expect(page.getByRole("dialog").textContent).toContain("Demandée une fois pour ces 2 commandes");
    expect(await axeViolations()).toEqual([]);
    await user.type(input, "made up{Enter}");
    expect(await screen.findByText("2 commandes approuvées.")).toBeTruthy();
    expect(await screen.findByText("Rien à approuver")).toBeTruthy();
    expect(page.queryByRole("dialog")).toBeNull();
    const sent = items().map(({ environment, project, command, fingerprint }) => ({ environment, project, command, fingerprint }));
    expect(approve.mock.calls).toEqual([[sent, "made up"]]);
    await vi.waitFor(() => expect(document.activeElement).toBe(screen.getByRole("heading", { level: 1 })));
  });

  it("keeps the dialog on a wrong passphrase, empties the field and says why", async () => {
    const user = userEvent.setup();
    const screen = await open();
    await user.click(screen.getByRole("button", all));
    const input = await field();
    await user.keyboard("{Enter}");
    expect((await page.findByRole("alert")).textContent).toContain("Saisissez la phrase secrète");
    expect(document.activeElement).toBe(input);
    await user.type(input, "wrong{Enter}");
    await vi.waitFor(() => expect(page.getByRole("alert").textContent).toContain("n'ouvre pas la clé opérateur"));
    expect(input.value).toBe("");
    expect(input.getAttribute("aria-invalid")).toBe("true");
    expect(document.activeElement).toBe(input);
    await user.type(input, "right{Enter}");
    expect(await screen.findByText("Rien à approuver")).toBeTruthy();
  });

  it("approves one command alone, without a passphrase on the workstation", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const approve = vi.spyOn(client, "approve");
    const screen = await open(client);
    await user.click(screen.getByRole("button", { name: "Approuver seule workspace.up de demo-lib sur local" }));
    const dialog = within(await page.findByRole("dialog"));
    expect(dialog.queryByLabelText(/Phrase secrète/)).toBeNull();
    await user.click(dialog.getByRole("button", { name: "Approuver" }));
    await vi.waitFor(() => expect(screen.queryByRole("region", { name: "workspace.up · demo-lib" })).toBeNull());
    expect(await screen.findByRole("region", { name: down })).toBeTruthy();
    expect(approve.mock.calls[0]).toEqual([[expect.objectContaining({ command: "workspace.up" })], undefined]);
  });

  it("asks no passphrase when ssh-agent holds the key", async () => {
    const user = userEvent.setup();
    const client = fakeClient({ configuration: { ...fake.configuration, ssh_agent: true } as never });
    const screen = await open(client);
    await user.click(screen.getByRole("button", all));
    const dialog = within(await page.findByRole("dialog"));
    expect(dialog.getByText("Clé prise dans ssh-agent.")).toBeTruthy();
    expect(dialog.queryByLabelText(/Phrase secrète/)).toBeNull();
  });

  it("says which environments refused a part of the batch", async () => {
    const user = userEvent.setup();
    const [first, second] = items();
    const client: DataClient = {
      ...fakeClient(),
      approve: async () => ({
        approved: [second!],
        failed: [{ environment: first!.environment, code: "operator_key", message: "not accepted" }],
      }),
    };
    const screen = await open(client);
    await user.click(screen.getByRole("button", all));
    await user.type(await field(), "made up{Enter}");
    expect(await screen.findByText("Commande approuvée.")).toBeTruthy();
    expect(screen.getByRole("alert").textContent).toContain("dev-server-1 : La clé opérateur n'a pas pu être utilisée");
  });

  it("approves nothing when something changed, and reads it again", async () => {
    const user = userEvent.setup();
    const client: DataClient = { ...fakeClient(), approve: async () => Promise.reject(new Error("it changed (review_changed)")) };
    const read = vi.spyOn(client, "approvals");
    const screen = await open(client);
    const before = read.mock.calls.length;
    await user.click(screen.getByRole("button", all));
    await user.type(await field(), "made up{Enter}");
    expect((await page.findByRole("alert")).textContent).toContain("Rien n'a été approuvé");
    await user.click(page.getByRole("button", { name: "Annuler" }));
    await vi.waitFor(() => expect(read.mock.calls.length).toBe(before + 1));
  });

  it("does not claim that nothing waits when environments did not answer", async () => {
    const screen = await open(fakeClient({ approvals: [] }));
    expect(screen.getByText("Liste incomplète")).toBeTruthy();
    expect(screen.queryByText(/Toutes les commandes de vos ateliers/)).toBeNull();
  });

  it("warns about a content that cannot be shown", async () => {
    const [one] = items();
    Object.assign(one!.files[0]!, { omitted: "binary", sha256: "ab12", lines: [], compared: false });
    const screen = await open(fakeClient({ approvals: [one!] }));
    expect(screen.getByText("Contenu non affiché")).toBeTruthy();
    expect(screen.getByText("ab12")).toBeTruthy();
  });
});

describe("where a waiting command is said", () => {
  it("on the overview, with the way to it", async () => {
    const screen = mount(fakeClient(), "#/overview");
    const links = await screen.findAllByRole("link", { name: /Relire et approuver/ });
    expect(links[0]!.getAttribute("href")).toBe("#/approvals");
  });

  it("on its workspace, and before the workspace is removed", async () => {
    const screen = mount(fakeClient(), "#/workspaces/dev-server-1%2Fdemo-site-feat-search");
    expect(await screen.findByText("Commande à approuver : workspace.down")).toBeTruthy();
    screen.getByRole("button", { name: "Supprimer l'atelier" }).click();
    const dialog = within(await page.findByRole("alertdialog"));
    expect(dialog.getByRole("link", { name: "Relire et approuver d'abord" })).toBeTruthy();
    // It can still be removed.
    expect(dialog.getByRole("button", { name: "Supprimer" }).getAttribute("aria-disabled")).toBeNull();
    expect(await axeViolations()).toEqual([]);
  });
});

describe("the ssh-agent option", () => {
  it("is off, warns before it is turned on, and is turned off at once", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const save = vi.spyOn(client, "saveConfiguration");
    const screen = mount(client, "#/configuration/approvals");
    const name = "Utiliser ssh-agent pour les approbations";
    const option = await screen.findByRole("switch", { name });
    expect(option.getAttribute("aria-checked")).toBe("false");
    await user.click(option);
    const dialog = await page.findByRole("dialog");
    const about = document.getElementById(dialog.getAttribute("aria-describedby")!)!;
    expect(about.textContent).toContain("ssh-add -c");
    expect(save).not.toHaveBeenCalled();
    await user.click(within(dialog).getByRole("button", { name: "Activer" }));
    await vi.waitFor(() => expect(option.getAttribute("aria-checked")).toBe("true"));
    expect(screen.getByText("Tout programme de votre compte peut utiliser la clé")).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
    await user.click(option);
    await vi.waitFor(() => expect(option.getAttribute("aria-checked")).toBe("false"));
    expect(save.mock.calls).toEqual([[{ ssh_agent: true }], [{ ssh_agent: false }]]);
  });
});

describe("a rule of a remote orchestrator", () => {
  const remote = () => {
    const rules = structuredClone(fake.rules) as unknown as ProjectRules[];
    const orchestrators = structuredClone(fake.orchestrators) as Orchestrator[];
    for (const one of rules) if (one.project === "demo-site") one.orchestrator = "dev-server-1";
    for (const one of orchestrators) {
      if (one.environment === "dev-server-1") Object.assign(one, { state: "running" });
      one.projects = one.environment === "dev-server-1" ? ["demo-site"] : one.projects.filter((p) => p !== "demo-site");
    }
    if (!orchestrators.some((o) => o.environment === "dev-server-1")) {
      orchestrators.push({ ...orchestrators[0]!, environment: "dev-server-1", projects: ["demo-site"] });
    }
    return fakeClient({ rules, orchestrators });
  };

  it("needs the passphrase to be turned on, and none to be turned off", async () => {
    const user = userEvent.setup();
    const client = remote();
    const enable = vi.spyOn(client, "enableRule");
    const screen = mount(client, "#/rules/demo-site");
    const name = "Relecture à l'ouverture d'une pull request sur local";
    const button = await screen.findByRole("switch", { name });
    await user.click(button);
    expect(enable).not.toHaveBeenCalled();
    await user.type(await field(), "made up{Enter}");
    await vi.waitFor(() => expect(screen.getByRole("switch", { name }).getAttribute("aria-checked")).toBe("true"));
    await user.click(screen.getByRole("switch", { name }));
    await vi.waitFor(() => expect(screen.getByRole("switch", { name }).getAttribute("aria-checked")).toBe("false"));
    expect(enable.mock.calls.map((c) => c.slice(4))).toEqual([[true, "made up"], [false, undefined]]);
  });
});

it("words the codes it knows, and leaves the others", () => {
  expect(codeOf(new Error("passphrase_refused"))).toBe("passphrase_refused");
  expect(codeOf(new Error("some words (operator_key)"))).toBe("operator_key");
  expect(explain(new Error("no route (unreachable)"))).toBe("no route (unreachable)");
});
