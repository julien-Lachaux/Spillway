import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient, type DataClient } from "../src/data/client";
import fake from "../src/data/fake.json";
import type { EnvironmentSnapshot, TrackedTask } from "../src/data/types";
import { isShared } from "../src/model";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

const api = "github.com/acme/demo-api";
const remote = "dev-server-1";
const add = (name: string, on: string) => ({ name: `Déclarer fiable… ${name} sur ${on}` });
const remove = (name: string, on: string) => ({ name: `Retirer la confiance… à ${name} sur ${on}` });
const passphrase = () => page.findByLabelText<HTMLInputElement>("Phrase secrète de la clé opérateur");

async function open(on: string, client: DataClient = fakeClient()) {
  const screen = mount(client, `#/environments/${on}`);
  const section = within(await screen.findByRole("region", { name: "Dépôts fiables" }));
  await section.findByRole("table");
  return { screen, section };
}

describe("the trusted repositories of an environment", () => {
  it("says for each repository whether it is trusted, and what follows", async () => {
    const { section } = await open(remote);
    const row = (name: string) => section.getByRole("row", { name: new RegExp(name.replaceAll(".", "\\.")) }).textContent;
    expect(row(api)).toContain("Non fiable");
    expect(row(api)).toContain("Aucun agent ne démarre ici");
    expect(row("github.com/acme/demo-site")).toContain("Fiable");
    expect(row("github.com/acme/demo-site")).toContain("agents en mode Conteneur");
    expect(row("github.com/acme/old-tool")).toContain("Fiable, mais absent");
    expect(section.queryByText(/est un rappel/)).toBeNull();
    expect(await axeViolations()).toEqual([]);
  });

  it("warns that the list of this workstation is no control", async () => {
    const { section } = await open("local");
    expect(section.getByText("Sur ce poste, cette liste est un rappel, pas un contrôle")).toBeTruthy();
  });

  it("asks to have read the repository, then the operator key, and gives the focus back", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const change = vi.spyOn(client, "changeTrust");
    const { screen, section } = await open(remote, client);
    await user.click(section.getByRole("button", add(api, remote)));
    const dialog = within(await page.findByRole("dialog"));
    expect(page.getByRole("dialog").textContent).toContain("sans isolation");
    const submit = dialog.getByRole("button", { name: "Déclarer fiable" });
    expect(submit.getAttribute("aria-disabled")).toBe("true");
    expect(document.getElementById(submit.getAttribute("aria-describedby")!)?.textContent).toContain("Cochez la case");
    expect(await axeViolations()).toEqual([]);
    await user.type(await passphrase(), "wrong{Enter}");
    expect(change).not.toHaveBeenCalled();

    await user.click(dialog.getByRole("checkbox", { name: /J'ai relu ce dépôt/ }));
    await user.click(submit);
    expect((await page.findByRole("alert")).textContent).toContain("n'ouvre pas la clé opérateur");
    await user.type(await passphrase(), "made up{Enter}");
    expect(await screen.findByText(`${api} est fiable sur ${remote}.`)).toBeTruthy();
    expect(change.mock.calls.at(-1)).toEqual([remote, api, true, "made up"]);
    const button = await section.findByRole("button", remove(api, remote));
    await vi.waitFor(() => expect(page.queryByRole("dialog")).toBeNull());
    expect(document.activeElement).toBe(button);
  });

  it("takes the trust back, and says what stops", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const change = vi.spyOn(client, "changeTrust");
    const { screen, section } = await open("local", client);
    const lib = "github.com/acme/demo-lib";
    await user.click(section.getByRole("button", remove(lib, "local")));
    const dialog = within(await page.findByRole("dialog"));
    expect(page.getByRole("dialog").textContent).toContain("plus aucun de ses agents ne démarrera sur local");
    expect(dialog.queryByLabelText(/Phrase secrète/)).toBeNull();
    expect(dialog.queryByRole("checkbox")).toBeNull();
    await user.click(dialog.getByRole("button", { name: "Retirer la confiance" }));
    expect(await screen.findByText(`Confiance retirée à ${lib} sur local.`)).toBeTruthy();
    expect(change.mock.calls).toEqual([["local", lib, false, undefined]]);
  });

  it("counts the sessions of a project in a group, which its tasks name without it", async () => {
    const user = userEvent.setup();
    const tasks = structuredClone(fake.tasks.filter((t) => t.task.id === "t-1")) as unknown as TrackedTask[];
    Object.assign(tasks[0]!.task, { project: "demo-cli", environment: "local" });
    const { section } = await open("local", fakeClient({ tasks }));
    await user.click(section.getByRole("button", remove("github.com/acme/demo-cli", "local")));
    expect((await page.findByRole("dialog")).textContent).toContain("La session en cours n'est pas arrêtée");
  });

  it("shows names as text, and why the list cannot be used", async () => {
    const client: DataClient = {
      ...fakeClient(),
      trustedRepositories: async () => ({
        problem: "trusted-repos.json is not readable",
        repositories: [{ repository: "<b>x</b>", project: "demo", trusted: false, mode: null }],
      }),
    };
    const { section } = await open(remote, client);
    expect(section.getByText("<b>x</b>")).toBeTruthy();
    expect(section.getByText(/aucun dépôt n'est fiable/)).toBeTruthy();
    expect(section.getByText(/mode des agents inconnu/)).toBeTruthy();
  });

  it("says that it could not be read", async () => {
    const client: DataClient = { ...fakeClient(), trustedRepositories: async () => Promise.reject(new Error("no")) };
    const screen = mount(client, `#/environments/${remote}`);
    const section = within(await screen.findByRole("region", { name: "Dépôts fiables" }));
    await vi.waitFor(() => expect(section.queryByText(/Lecture des dépôts/)).toBeNull());
    expect(section.queryByRole("table")).toBeNull();
  });
});

it("a machine is shared with several projects, another role than dev, or its user", () => {
  const base = structuredClone(fake.environments.find((e) => e.name === remote)) as unknown as EnvironmentSnapshot;
  const with_ = (roles: string[], count: number, address: string | null = "a@b") =>
    isShared({ ...base, address, info: { ...base.info!, roles } as never, repositories: base.repositories!.slice(0, count) });
  expect(with_(["dev"], 1)).toBe(false);
  expect(with_(["dev"], 2)).toBe(true);
  expect(with_(["dev", "runner"], 1)).toBe(true);
  expect(with_(["dev"], 1, null)).toBe(true);
});
