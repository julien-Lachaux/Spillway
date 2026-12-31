import userEvent from "@testing-library/user-event";
import { within } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";

import { fakeClient, type DataClient } from "../src/data/client";
import fake from "../src/data/fake.json";
import type { EnvironmentSnapshot } from "../src/data/types";
import { text } from "../src/strings";
import { axeViolations } from "./axe";
import { withoutLocal } from "../stories/screens/scenarios";
import { choose, mount, unmountAll } from "./mount";

afterEach(unmountAll);

async function row(name: string) {
  const screen = mount(fakeClient());
  const header = await screen.findByRole("rowheader", { name: new RegExp(`^${name}`) });
  return header.closest("tr") as HTMLElement;
}

describe("the environments screen", () => {
  it("lists every environment, linking those that have a name", async () => {
    const screen = mount(fakeClient());
    expect(await screen.findAllByRole("rowheader")).toHaveLength(fake.environments.length);
    expect(screen.getByRole("link", { name: "dev-server-1" }).getAttribute("href")).toBe(
      "#/environments/dev-server-1",
    );
    expect(screen.queryByRole("link", { name: /dev-server-5/ })).toBeNull();
  });

  it.each([
    ["local", "Joignable", "2 / 4"],
    ["dev-server-2", "Injoignable", "1 / 4"],
    ["dev-server-3", "Incompatible", "Incompatible (contrat)"],
    ["dev-server-4", "Injoignable", "Inconnu"],
    ["agent@dev-server-5", "Non confirmé", "Ajouter un environnement"],
  ])("shows the state of %s", async (name, status, detail) => {
    const found = await row(name);
    expect(found.textContent).toContain(status);
    expect(found.textContent).toContain(detail);
  });
});

describe("the workstation without its own spillway-env", () => {
  it("is said not installed, with nothing to deal with nor to switch on", async () => {
    const screen = mount(fakeClient(withoutLocal()));
    const line = (await screen.findByRole("rowheader", { name: /^local/ })).closest("tr")!;
    expect(within(line).getByText("Non installé").getAttribute("data-severity")).toBe("none");
    expect(line.classList.contains("is-stale")).toBe(false);
    expect(document.body.textContent).not.toMatch(/injoignable|allumé/i);
    expect(document.querySelector(".banner")).toBeNull();
    expect(await axeViolations()).toEqual([]);
  });

  it.each([
    ["#/projects", "Projets"],
    ["#/projects/demo-site", "demo-site"],
  ])("is not among what could not be read, on %s", async (hash, title) => {
    const screen = mount(fakeClient(withoutLocal()), hash);
    await screen.findByRole("heading", { level: 1, name: title });
    await screen.findAllByRole("link", { name: /demo-site|fix/ });
    expect(document.querySelector("main .reason")).toBeNull();
  });

  it("is not offered for a new project", async () => {
    const user = userEvent.setup();
    mount(fakeClient(withoutLocal()), "#/new-project");
    const screen = within(document.body);
    await user.type(await screen.findByLabelText("Nom du projet"), "demo-new{Enter}");
    expect(await screen.findByRole("radio", { name: /dev-server-1/ })).toBeTruthy();
    expect(screen.queryByRole("radio", { name: /local/ })).toBeNull();
  });

  it("says on its page what is missing, and where the documentation tells of it", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(withoutLocal()), "#/environments/local");
    const said = await screen.findByText(/spillway-env n'est pas installé sur ce poste/);
    expect(said.closest(".banner")!.getAttribute("data-severity")).toBe("info");
    expect(screen.queryByRole("heading", { name: "Rôles" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Que faire ?" }));
    expect(await screen.findByText(/An environment is a Linux system|Un environnement est un système Linux/)).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
  });
});

it("says above the list why an environment does not answer or cannot be acted on", async () => {
  const screen = mount(fakeClient());
  expect(await screen.findByText(/connection timed out/)).toBeTruthy();
  expect(screen.getByText(/update the spillway client/)).toBeTruthy();
});

async function detail(name: string) {
  const screen = mount(fakeClient(), `#/environments/${name}`);
  await screen.findByRole("heading", { level: 1, name });
  return screen;
}
const card = (screen: Awaited<ReturnType<typeof detail>>, name: string) =>
  screen.getByRole("region", { name });

describe("the environment screen", () => {
  it("shows what the environment reports", async () => {
    const screen = await detail("dev-server-1");
    expect(card(screen, "Rôles").textContent).toContain("Runner");
    expect(card(screen, "spillway-env").textContent).toContain("Correctifs");
    expect(card(screen, "Vérifications").textContent).toContain("Identité Git");
    expect(card(screen, "Vérifications").querySelector('[data-severity="danger"]')?.textContent).toBe(text.checkFailed);
    expect(card(screen, "Connexion").textContent).toContain("podman");
    expect(await within(card(screen, "Charge")).findByRole("img", { name: "1 runs en cours sur 1" })).toBeTruthy();
  });

  it("shows the workspaces, repositories and runs in tabs, by keyboard", async () => {
    const user = userEvent.setup();
    const screen = await detail("dev-server-1");
    const tab = screen.getByRole("tab", { name: "Ateliers" });
    expect(screen.getByRole("tabpanel").textContent).toContain("demo-site-feat-search");
    expect(screen.getByRole("tabpanel").textContent).toContain("Une commande du projet a échoué");
    expect(document.body.textContent).not.toContain("ended with status");
    tab.focus();
    await user.keyboard("{ArrowRight}");
    expect(screen.getByRole("tab", { name: "Répertoires" }).getAttribute("aria-selected")).toBe("true");
    expect(screen.getByRole("tabpanel").textContent).toContain("github/acme/demo-api");
    await user.keyboard("{ArrowRight}");
    await expect.poll(() => screen.getByRole("tabpanel").textContent).toContain("run-1");
    expect(screen.getByRole("tabpanel").textContent).toContain("code 1");
  });

  it("keeps the last known data of an unreachable environment, marked as old", async () => {
    const screen = await detail("dev-server-2");
    expect(screen.getByText(/connection timed out/)).toBeTruthy();
    expect(screen.getByText(/Dernières données connues/)).toBeTruthy();
    expect(card(screen, "Ressources").textContent).toContain("Mesures indisponibles");
    expect(screen.getByRole("tabpanel").textContent).toContain("demo-api-feat-tokens");
  });

  it("does not take never read for empty", async () => {
    const screen = await detail("dev-server-4");
    expect(screen.getByRole("tabpanel").textContent).toContain("Ateliers inconnus");
    expect(card(screen, "Vérifications").textContent).toContain("Jamais vérifié");
  });

  it("says that a runner does not answer", async () => {
    const [, one] = fake.environments as unknown as EnvironmentSnapshot[];
    const client = fakeClient();
    const screen = mount(
      { ...client, listRuns: () => Promise.reject(new Error("no")) },
      `#/environments/${one!.name}`,
    );
    const user = userEvent.setup();
    await user.click(await screen.findByRole("tab", { name: "File" }));
    expect(await screen.findByText(/le runner ne répond pas/)).toBeTruthy();
  });

  it("shows the last known runs of a silent runner, dated and not counted as running", async () => {
    const [, one] = fake.environments as unknown as EnvironmentSnapshot[];
    const environments = [{ ...one!, status: "stale" as const }];
    const screen = mount(fakeClient({ environments }), `#/environments/${one!.name}`);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("tab", { name: "File" }));
    const panel = await screen.findByRole("tabpanel");
    await expect.poll(() => panel.textContent).toContain("run-1");
    expect(panel.textContent).toContain("Périmé : lu le");
    expect(screen.queryByRole("img", { name: /runs en cours/ })).toBeNull();
  });

  it("says when the environment is not known", async () => {
    const screen = mount(fakeClient(), "#/environments/nowhere");
    expect(await screen.findByText("Cet environnement n'est pas connu.")).toBeTruthy();
  });

  it.each(["#/environments", "#/environments/dev-server-1"])(
    "has no violation that axe can see without a browser on %s",
    async (hash) => {
      const screen = mount(fakeClient(), hash);
      await screen.findByRole("heading", { level: 1 });
      await screen.findAllByRole("table");
      expect(await axeViolations()).toEqual([]);
    },
  );
});

describe("the settings of an environment", () => {
  const user = () => userEvent.setup();
  const dialog = () => within(document.body).findByRole("dialog");
  const open = async (screen: Awaited<ReturnType<typeof detail>>, name: string) => {
    const actions = user();
    await actions.click(await screen.findByRole("button", { name }));
    return [actions, within(await dialog())] as const;
  };
  const apply = (form: ReturnType<typeof within>) => form.getByRole("button", { name: "Appliquer" });

  it("applies the roles of this workstation at once", async () => {
    const screen = await detail("local");
    const [actions, form] = await open(screen, "Modifier les rôles");
    expect(form.getByText(/pas de service root/)).toBeTruthy();
    expect(apply(form).getAttribute("aria-disabled")).toBe("true");
    await actions.click(form.getByRole("checkbox", { name: "Orchestrateur" }));
    await actions.click(apply(form));
    expect(await screen.findByText("Rôles de local mis à jour.")).toBeTruthy();
    await expect.poll(() => card(screen, "Rôles").textContent).toContain("Orchestrateur");
  });

  it("ties a refusal to the role it concerns", async () => {
    const screen = await detail("dev-server-1");
    const [actions, form] = await open(screen, "Modifier les rôles");
    const dev = form.getByRole("checkbox", { name: "Dev" });
    await actions.click(dev);
    expect(dev.getAttribute("aria-invalid")).toBe("true");
    const why = document.getElementById(dev.getAttribute("aria-describedby")!.split(" ")[1]!)!;
    expect(why.textContent).toContain("Dev ne peut pas être retiré : 3 ateliers");
    expect(apply(form).getAttribute("aria-disabled")).toBe("true");
    await actions.click(dev);
    expect(form.queryByText(/ne peut pas être retiré/)).toBeNull();
    expect(await axeViolations()).toEqual([]);
  });

  /** `dev-server-1` as given, beside another runner; the runner requests are kept. */
  function withRunners(runner: string | null) {
    const all = structuredClone(fake.environments) as unknown as EnvironmentSnapshot[];
    const first = all[1]!;
    first.info!.runner = runner;
    const other = structuredClone(first);
    Object.assign(other, { name: "dev-server-9", address: "agent@dev-server-9" });
    Object.assign(other.info!, { name: "dev-server-9", roles: ["runner"], runner: null });
    const client = fakeClient({ environments: [...all, other] });
    const asked: unknown[] = [];
    client.requestRunner = async (...args) => (asked.push(args), true);
    return { screen: mount(client, "#/environments/dev-server-1"), asked };
  }

  it("asks nothing for a runner that only root attaches, and says why", async () => {
    const { screen, asked } = withRunners(null);
    const [actions, form] = await open(screen, "Modifier le runner");
    // It has no runner yet: nothing changed.
    expect(apply(form).getAttribute("aria-disabled")).toBe("true");
    const field = form.getByRole("combobox", { name: "Runner" });
    await choose(actions, field, "dev-server-9");
    expect(field.getAttribute("aria-invalid")).toBe("true");
    expect(form.getByRole("alert").textContent).toContain("Rattachez-le en root");
    expect(apply(form).getAttribute("aria-disabled")).toBe("true");
    await actions.click(apply(form));
    expect(asked).toEqual([]);
  });

  it("asks a remote environment to remove the runner in place", async () => {
    const { screen, asked } = withRunners("dev-server-9");
    const [actions, form] = await open(screen, "Modifier le runner");
    await choose(actions, form.getByRole("combobox", { name: "Runner" }), "Aucun : exécuter les runs ici");
    await actions.click(apply(form));
    expect(await screen.findByText(/Demande envoyée/)).toBeTruthy();
    expect(asked).toEqual([["dev-server-1", null]]);
  });

  it.each([
    ["not listed", []],
    ["silent", [{ environment: "local", state: "unknown" as const, since: null, version: null, projects: [], stopped: [], own: false }]],
  ])("asks a confirmation to remove an orchestrator that is %s", async (_, orchestrators) => {
    const environments = structuredClone(fake.environments) as unknown as EnvironmentSnapshot[];
    environments[0]!.info!.roles = ["sensei", "dev", "orchestrator"];
    const client = fakeClient({ environments, orchestrators });
    const asked: unknown[] = [];
    client.requestRoles = async (...args) => (asked.push(args), false);
    const screen = mount(client, "#/environments/local");
    await screen.findByRole("heading", { level: 1, name: "local" });
    const [actions, form] = await open(screen, "Modifier les rôles");
    const orchestrator = form.getByRole("checkbox", { name: "Orchestrateur" });
    await actions.click(orchestrator);
    expect(form.getByText(/état inconnu/)).toBeTruthy();
    expect(apply(form).getAttribute("aria-disabled")).toBe("true");
    await actions.click(apply(form));
    expect(asked).toEqual([]);
    const confirm = () => form.getByRole("checkbox", { name: /sans connaître son état/ }) as HTMLInputElement;
    await actions.click(confirm());
    // Ticked again, then removed again: the confirmation is asked again.
    await actions.click(orchestrator);
    await actions.click(orchestrator);
    expect(confirm().checked).toBe(false);
    await actions.click(confirm());
    expect(await axeViolations()).toEqual([]);
    await actions.click(apply(form));
    expect(await screen.findByText("Rôles de local mis à jour.")).toBeTruthy();
    expect(asked).toEqual([["local", ["dev"]]]);
  });

  it("shows whether the identity is set and never an address", async () => {
    const screen = await detail("dev-server-1");
    await expect.poll(() => card(screen, "Identité Git").textContent).toContain("non défini");
    const [actions, form] = await open(screen, "Configurer l'identité Git");
    const save = form.getByRole("button", { name: "Enregistrer" });
    await actions.type(form.getByLabelText("E-mail GitHub"), "first@example.com");
    expect(save.getAttribute("aria-disabled")).toBe("true");
    await actions.type(form.getByLabelText("E-mail GitLab"), "second@example.com");
    expect(await axeViolations()).toEqual([]);
    await actions.click(save);
    expect(await screen.findByText("Identité Git enregistrée.")).toBeTruthy();
    await expect.poll(() => card(screen, "Identité Git").textContent).not.toContain("non défini");
    expect(document.body.innerHTML).not.toContain("@example.com\"");
    expect(document.body.textContent).not.toContain("first@");
    // Nothing typed is still there.
    const [, again] = await open(screen, "Configurer l'identité Git");
    expect((again.getByLabelText("E-mail GitHub") as HTMLInputElement).value).toBe("");
  });

  it("changes nothing on an environment that does not answer", async () => {
    const screen = await detail("dev-server-2");
    const button = screen.getByRole("button", { name: "Configurer l'identité Git" });
    expect(button.getAttribute("aria-disabled")).toBe("true");
    expect(card(screen, "Identité Git").textContent).toContain("ne répond pas");
  });

  it("writes the load once", async () => {
    const screen = await detail("local");
    expect(card(screen, "Ateliers").textContent!.match(/2 \/ 4/g)).toHaveLength(1);
  });
});

describe("the columns of the list", () => {
  it("separates the limit from its use, and checks a row", async () => {
    const found = await row("local");
    const cells = within(found).getAllByRole("cell");
    expect(cells[5]!.textContent!.trim()).toMatch(/^4/);
    expect(cells[6]!.textContent!.trim()).toBe("2 / 4");
    const actions = userEvent.setup();
    await actions.click(within(found).getByRole("button", { name: "Vérifier la connexion de local" }));
    expect(await within(document.body).findByText("Vérifications refaites.")).toBeTruthy();
    expect(within(found).getByRole("link", { name: "Détail de local" }).getAttribute("href")).toBe("#/environments/local");
  });
});

describe("the roles of a new environment", () => {
  async function add(tick: string[], address = "agent@dev-9", patch: (client: DataClient) => void = () => {}) {
    const client = fakeClient();
    const asked: unknown[] = [];
    client.requestRoles = async (...args) => (asked.push(args), true);
    patch(client);
    const screen = mount(client, "#/add-environment");
    const actions = userEvent.setup();
    const page = within(document.body);
    await actions.type(await page.findByLabelText(/^Nom/), "dev-9");
    await actions.type(page.getByLabelText(/^Adresse/), address);
    // `Dev` is ticked from the start.
    for (const name of tick) await actions.click(page.getByRole("checkbox", { name: new RegExp(`^${name}`) }));
    await actions.click(page.getByRole("button", { name: "Tester la connexion" }));
    await actions.click(await page.findByRole("checkbox", { name: /Cette empreinte/ }));
    await actions.click(page.getByRole("button", { name: "Ajouter" }));
    return { screen, page, actions, asked };
  }
  const added = (screen: Awaited<ReturnType<typeof add>>["screen"]) =>
    screen.findByRole("heading", { level: 1, name: "dev-9" });

  it("says that the ticked roles replace those of the server", async () => {
    mount(fakeClient(), "#/add-environment");
    expect(await within(document.body).findByText(/Ils remplacent ceux que la machine porte déjà/)).toBeTruthy();
  });

  it("asks for the ticked ones once added, when none is removed", async () => {
    const { screen, asked } = await add(["Runner"]);
    await added(screen);
    expect(asked).toEqual([["dev-9", ["dev", "runner"]]]);
  });

  it.each([
    ["Garder les rôles en place", []],
    ["Remplacer les rôles", [["dev-9", ["dev"]]]],
  ])("warns before removing a role: %s", async (button, sent) => {
    const { screen, page, actions, asked } = await add([], "agent@orchestrator-9");
    expect((await page.findByText(/elle retirerait/)).textContent).toContain("Orchestrateur");
    expect(asked).toEqual([]);
    expect(await axeViolations()).toEqual([]);
    await actions.click(page.getByRole("button", { name: button }));
    await added(screen);
    expect(asked).toEqual(sent);
  });

  it("warns when the roles in place cannot be read", async () => {
    const { page, asked } = await add([], "agent@dev-9", (client) => {
      const list = client.listEnvironments;
      client.listEnvironments = async () =>
        (await list()).map((e) => (e.name === "dev-9" ? { ...e, info: null } : e));
    });
    expect(await page.findByText(/rôles en place sont inconnus/)).toBeTruthy();
    expect(asked).toEqual([]);
  });
});
