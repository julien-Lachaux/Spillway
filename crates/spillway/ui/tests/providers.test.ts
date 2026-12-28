import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient, type FakeData } from "../src/data/client";
import fake from "../src/data/fake.json";
import { freedoms, installed, starters } from "../src/provider-starters";
import { axeViolations } from "./axe";
import { choose, mount, unmountAll } from "./mount";

afterEach(unmountAll);

const LIST = "#/configuration/providers";
const NEW = `${LIST}/new`;
const nothing = { configuration: { ...fake.configuration, providers: [] } } as unknown as Partial<FakeData>;
const field = (name: string | RegExp) => page.findByLabelText<HTMLInputElement>(name);
const press = async (user: ReturnType<typeof userEvent.setup>, name: string | RegExp) =>
  user.click(await page.findByRole("button", { name }));

describe("the starters", () => {
  it("limit Claude Code without a sandbox, and tell the commands that let the agent run anything", () => {
    const [claude, nvidia] = starters;
    expect(freedoms(claude!.command)).toEqual([]);
    expect(freedoms(claude!.isolated)).toEqual(["--dangerously-skip-permissions"]);
    expect(freedoms(nvidia!.command)).toEqual(["--auto"]);
    for (const word of ["Bash", "Bash(*)", "Read, Bash", "Bash,Edit", "bypassPermissions", "--allowedTools=Bash"]) {
      expect(freedoms(["--allowedTools", word]), word).toEqual([word]);
    }
    expect(freedoms(["--allowedTools", "Bash(git add *),Edit", "--tools", "Bash"])).toEqual([]);
  });

  it("find a tool where it installs itself, and guess its names of models when they can", () => {
    const [claude, nvidia, google] = starters;
    expect(installed(claude!, [{ name: "~/.local/bin/claude", path: "/home/me/.local/bin/claude" }])).toBe("/home/me/.local/bin/claude");
    expect(installed(claude!, [{ name: "opencode", path: "/bin/opencode" }])).toBeUndefined();
    expect(claude!.model("anthropic/some-model@20260101")).toBe("some-model");
    expect(google!.model("google/some-model@20260101")).toBe("google/some-model");
    expect(nvidia!.model("nvidia/some-model@20260101")).toBeNull();
  });
});

describe("the list of the providers", () => {
  it("says what to do when nothing is declared, and shows a tool that is installed", async () => {
    const user = userEvent.setup();
    mount(fakeClient(nothing), LIST);
    expect(await page.findByText("Aucun fournisseur déclaré à Spillway")).toBeTruthy();
    expect(page.getByText("Se connecter à un outil dans un terminal ne le déclare pas", { exact: false })).toBeTruthy();
    expect(await page.findByText("Claude Code · installé sur local", { exact: false })).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
    await user.click(page.getByRole("link", { name: "Déclarer Claude Code sur local" }));
    expect((await field("Nom du fournisseur")).value).toBe("anthropic");
    expect((await field("Commande de l'agent")).value.split("\n")[0]).toBe("/home/me/.local/bin/claude");
  });

  it("shows the models without a provider, and what never gets private code", async () => {
    mount(fakeClient(), LIST);
    expect(await page.findByText("n'ont pas de fournisseur déclaré : top-provider", { exact: false })).toBeTruthy();
    const row = page.getByRole("rowheader", { name: /medium-free/ }).closest("tr")!;
    expect(within(row).getByText("Interdit")).toBeTruthy();
    expect(within(row).getByText("Déclaré sur local")).toBeTruthy();
  });

  it("removes one after a question, on a local environment only", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const remove = vi.spyOn(client, "removeProvider");
    mount(client, LIST);
    await user.click(await page.findByLabelText("Autres actions : other-provider sur dev-server-1"));
    expect(page.getByRole("button", { name: "Retirer other-provider de dev-server-1" }).getAttribute("aria-disabled")).toBe("true");
    expect(page.getByText("sudoedit /etc/spillway/providers.toml", { exact: false })).toBeTruthy();
    await user.click(page.getByLabelText("Autres actions : example-provider sur local"));
    await press(user, "Retirer example-provider de local");
    await user.click(within(await page.findByRole("alertdialog")).getByRole("button", { name: "Retirer" }));
    expect(await page.findByText("example-provider est retiré de local.")).toBeTruthy();
    expect(remove).toHaveBeenCalledWith("local", "example-provider");
    expect(page.queryByRole("rowheader", { name: "example-provider" })).toBeNull();
  });
});

describe("the form of a provider", () => {
  it("shows what will be run and written, then saves the key, the provider, and tests it", async () => {
    const user = userEvent.setup();
    const client = fakeClient(nothing);
    const key = vi.spyOn(client, "saveProviderKey");
    const save = vi.spyOn(client, "saveProvider");
    mount(client, NEW);
    await user.click(await page.findByLabelText("Autoriser aussi les modes sandbox et conteneur"));
    expect(await axeViolations()).toEqual([]);
    await press(user, "Relire");
    expect(await page.findByText("Collez la clé, ou videz le nom de la variable.")).toBeTruthy();
    expect(document.activeElement).toBe(await field("Clé"));
    await user.type(await field("Clé"), "made up");
    await press(user, "Relire");
    expect(document.activeElement).toBe(await page.findByRole("heading", { name: "Relire avant d'enregistrer" }));
    expect(page.getByLabelText("Spillway lancera cette commande").textContent).toContain("/home/me/.local/bin/claude");
    expect(page.getByLabelText(/Ce qui sera écrit/).textContent).toContain("[providers.anthropic.container]");
    // The ready-made command is limited: nothing to warn about.
    expect(page.queryByText("n'importe quelle commande", { exact: false })).toBeNull();
    expect(document.body.textContent).not.toContain("made up");
    expect(save.mock.calls.map(([, , write]) => write)).toEqual([false]);
    expect(await axeViolations()).toEqual([]);

    await press(user, "Enregistrer et tester");
    expect(await page.findByText("anthropic testé sur local : connecté.")).toBeTruthy();
    expect(key).toHaveBeenCalledWith("local", "anthropic", "made up");
    expect(key.mock.invocationCallOrder[0]!).toBeLessThan(save.mock.invocationCallOrder[1]!);
    expect(JSON.stringify(save.mock.calls)).not.toContain("made up");
    expect(location.hash).toBe(LIST);
    expect(page.getByRole("rowheader", { name: "anthropic" })).toBeTruthy();
  });

  it("keeps what was typed when going back, and says why the environment refuses", async () => {
    const user = userEvent.setup();
    mount(fakeClient(nothing), NEW);
    await user.click(await page.findByLabelText(/Autre outil/));
    await press(user, "Relire");
    expect(await page.findByText("Indiquez au moins le programme.")).toBeTruthy();
    expect(document.activeElement).toBe(await field("Nom du fournisseur"));
    await user.type(await field("Nom du fournisseur"), "refused");
    await user.type(await field("Commande de l'agent"), "agent");
    await press(user, "Relire");
    expect(await page.findByText("`command` holds what looks like a key")).toBeTruthy();
    await user.clear(await field("Nom du fournisseur"));
    await user.type(await field("Nom du fournisseur"), "mine");
    await press(user, "Relire");
    await press(user, "Retour");
    expect((await field("Nom du fournisseur")).value).toBe("mine");
  });

  it("warns about the names it cannot guess, and gives those that are typed", async () => {
    const user = userEvent.setup();
    const client = fakeClient(nothing);
    const matrix = await client.modelMatrix();
    client.modelMatrix = async () => ({
      ...matrix,
      models: [{ ...matrix.models[1]!, id: "nvidia/one@1", provider: "nvidia" }],
    });
    const save = vi.spyOn(client, "saveProvider");
    mount(client, NEW);
    await user.click(await page.findByLabelText(/OpenCode avec NVIDIA/));
    expect(await page.findByText("1 modèle sans nom pour l'outil", { exact: false })).toBeTruthy();
    expect(page.getByText("Jamais pour du code privé")).toBeTruthy();
    await user.type(await field("Nom de nvidia/one@1 pour l'outil"), "nvidia/maker/one");
    expect(page.queryByText("sans nom pour l'outil", { exact: false })).toBeNull();
    await press(user, "Relire");
    await page.findByRole("heading", { name: "Relire avant d'enregistrer" });
    expect(page.getByText("Avec --auto, l'agent lance n'importe quelle commande sans demander", { exact: false })).toBeTruthy();
    expect(save.mock.calls[0]![1].models).toEqual({ "nvidia/one@1": "nvidia/maker/one" });
  });

  it("only gives what root writes on a remote environment", async () => {
    const user = userEvent.setup();
    const client = fakeClient({
      ...nothing,
      installed: { "dev-server-1": [{ name: "claude", path: "/usr/bin/claude" }] },
    });
    const save = vi.spyOn(client, "saveProvider");
    mount(client, NEW);
    await choose(user, await page.findByRole("combobox", { name: "Environnement" }), "dev-server-1");
    await user.click(await page.findByLabelText("Autoriser aussi les modes sandbox et conteneur"));
    expect(page.queryByLabelText("Clé")).toBeNull();
    await press(user, "Relire");
    expect(await page.findByText("C'est à root d'écrire ce fichier")).toBeTruthy();
    expect(document.body.textContent).toContain('-g "$(id -gn agent)" /dev/stdin /etc/spillway/keys/anthropic');
    expect(await axeViolations()).toEqual([]);
    await press(user, "C'est écrit : vérifier");
    expect(await page.findByText("anthropic n'est pas déclaré sur dev-server-1", { exact: false })).toBeTruthy();
    expect(save.mock.calls.every(([, , write]) => !write)).toBe(true);
  });

  it("quotes what the environment says in the commands root is to run", async () => {
    const user = userEvent.setup();
    const client = fakeClient(nothing);
    const read = client.providerSettings;
    client.providerSettings = async (...asked) => ({ ...(await read(...asked)), editable: false, account: "a; it's b" });
    mount(client, NEW);
    await user.click(await page.findByLabelText("Autoriser aussi les modes sandbox et conteneur"));
    await press(user, "Relire");
    await page.findByText("C'est à root d'écrire ce fichier");
    expect(document.body.textContent).toContain(`$(id -gn 'a; it'\\''s b')`);
  });

  it("says that a provider removed since is not declared, without a form", async () => {
    mount(fakeClient(nothing), `${LIST}/edit%2Flocal%2Fgone`);
    expect(await page.findByText("gone n'est pas déclaré sur local", { exact: false })).toBeTruthy();
    expect(page.queryByRole("button", { name: "Relire" })).toBeNull();
    expect(await axeViolations()).toEqual([]);
  });

  it("changes one, and keeps its name", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const save = vi.spyOn(client, "saveProvider");
    mount(client, LIST);
    await user.click(await page.findByLabelText("Autres actions : example-provider sur local"));
    await user.click(page.getByRole("link", { name: "Modifier example-provider sur local" }));
    expect(await page.findByRole("heading", { name: "Modifier le fournisseur example-provider" })).toBeTruthy();
    expect(page.queryByLabelText("Nom du fournisseur")).toBeNull();
    const quota = await field("Quota (facultatif)");
    await user.clear(quota);
    await user.type(quota, "10 par jour");
    await press(user, "Relire");
    await press(user, "Enregistrer et tester");
    expect(await page.findByText("10 par jour")).toBeTruthy();
    expect(save.mock.calls[1]![1]).toMatchObject({ provider: "example-provider", quota: "10 par jour", container: null });
  });
});
