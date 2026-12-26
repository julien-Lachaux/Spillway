import { within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient, type DataClient } from "../src/data/client";
import fake from "../src/data/fake.json";
import type { Orchestrator, ProjectRules } from "../src/data/types";
import { duration } from "../src/format";
import { commandText } from "../src/model";
import { ruleTrigger } from "../src/strings";
import { axeViolations } from "./axe";
import { mount, unmountAll, choose } from "./mount";

afterEach(unmountAll);

const rules = () => structuredClone(fake.rules) as unknown as ProjectRules[];
const orchestrators = (state: Orchestrator["state"]) =>
  (structuredClone(fake.orchestrators) as Orchestrator[]).map((o) => (o.environment === "local" ? { ...o, state } : o));
const security = "Analyse de sécurité à chaque push";
const nightly = "Audit nocturne des dépendances";

async function open(client: DataClient = fakeClient(), hash = "#/rules/demo-site") {
  const screen = mount(client, hash);
  await screen.findByText("Définitions en lecture seule");
  return screen;
}

describe("the rules screen", () => {
  it("shows the event, what is launched, where, and the switches of each rule", async () => {
    const screen = await open();
    const agent = within(screen.getByRole("region", { name: security }));
    expect(agent.getByText("Push sur n'importe quelle branche")).toBeTruthy();
    expect(agent.getByText(/Environnement dev/)).toBeTruthy();
    expect(agent.getByRole("link", { name: "Relecteur sécurité" }).getAttribute("href")).toBe(
      "#/projects/demo-site/agent-review-security",
    );
    expect(agent.getAllByRole("switch").map((s) => s.getAttribute("aria-label"))).toEqual([
      `${security} sur dev-server-1`,
      `${security} sur local`,
    ]);
    const run = within(screen.getByRole("region", { name: nightly }));
    expect(run.getByText("make audit")).toBeTruthy();
    expect(run.getByText("Tous les jours à 02:00 (Europe/Paris)")).toBeTruthy();
    expect(run.getByText("Runner")).toBeTruthy();
    expect(run.getByText(/est manqué si le poste est éteint/)).toBeTruthy();
    expect(screen.getByText("Ces règles ne se déclenchent que poste allumé")).toBeTruthy();
  });

  it("enables a rule on one environment with the keyboard, and keeps the focus", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const enable = vi.spyOn(client, "enableRule");
    const screen = await open(client);
    const name = "Relecture à l'ouverture d'une pull request sur local";
    const button = screen.getByRole("switch", { name });
    expect(button.getAttribute("aria-checked")).toBe("false");
    button.focus();
    await user.keyboard(" ");
    await expect.poll(() => screen.getByRole("switch", { name }).getAttribute("aria-checked")).toBe("true");
    expect(enable.mock.calls).toEqual([["local", "demo-site", "review", "local", true, undefined]]);
    expect(document.activeElement).toBe(screen.getByRole("switch", { name }));
    expect(await screen.findByText(/activée sur local/)).toBeTruthy();
  });

  it("says so when the orchestrator refuses", async () => {
    const user = userEvent.setup();
    const client: DataClient = { ...fakeClient(), enableRule: async () => Promise.reject(new Error("not_permitted")) };
    const screen = await open(client);
    const button = screen.getByRole("switch", { name: `${security} sur local` });
    await user.click(button);
    expect((await screen.findByRole("alert")).textContent).toContain("not_permitted");
    expect(button.getAttribute("aria-checked")).toBe("true");
  });

  it("flags a rule whose agent is turned off, and still links to the agent", async () => {
    const user = userEvent.setup();
    const screen = await open(fakeClient(), "#/rules/demo-api");
    const card = within(screen.getByRole("region", { name: "Relecture avant une version" }));
    expect(card.getByText(/la règle ne démarre pas/)).toBeTruthy();
    expect(card.getByText("Agent désactivé dans le projet")).toBeTruthy();
    await user.click(card.getAllByRole("link", { name: "Relecteur de version" })[0]!);
    await screen.findByRole("heading", { level: 1, name: "demo-api" });
    await expect.poll(() => document.activeElement?.id).toBe("agent-review-release");
    expect(document.activeElement!.closest("tr")!.textContent).toContain("Désactivé par la définition du projet");
  });

  it("does not enable where the rule cannot run, but always lets it be turned off", async () => {
    const user = userEvent.setup();
    const all = rules();
    all[0]!.rules[1]!.environments[1]!.enabled = true;
    const client = fakeClient({ rules: all });
    const enable = vi.spyOn(client, "enableRule");
    const screen = await open(client, "#/rules/demo-api");
    const closed = screen.getByRole("switch", { name: `${security} sur dev-server-2` });
    expect(closed.getAttribute("aria-disabled")).toBe("true");
    expect(document.getElementById(closed.getAttribute("aria-describedby")!)!.textContent).toBe("Environnement injoignable.");
    await user.click(closed);
    expect(enable).not.toHaveBeenCalled();
    await user.click(screen.getByRole("switch", { name: "Relecture avant une version sur dev-server-2" }));
    expect(enable).toHaveBeenCalledOnce();
  });

  it("opens the history with the keyboard and says why a pass failed", async () => {
    const user = userEvent.setup();
    const screen = await open();
    const card = within(screen.getByRole("region", { name: nightly }));
    const summary = card.getByText(/^Historique des passages \(2\)/);
    // jsdom opens no <details> by the keyboard: its click is what Enter gives.
    await user.click(summary);
    const table = await card.findByRole("region", { name: `Historique des passages : ${nightly}` });
    expect(within(table).getAllByRole("row")).toHaveLength(3);
    expect(table.textContent).toContain("La commande a échoué");
    expect(table.textContent).toContain("Heure manquée");
    expect(await axeViolations()).toEqual([]);
  });

  it.each([
    ["stopped", "L'orchestrateur de demo-site est arrêté.", "Démarrer l'orchestrateur"],
    ["running", "L'orchestrateur de demo-site tourne sur le poste.", "Changer d'orchestrateur"],
  ] as const)("warns while the orchestrator is %s", async (state, detail, action) => {
    const screen = await open(fakeClient({ orchestrators: orchestrators(state) }));
    expect(screen.getByText(new RegExp(detail))).toBeTruthy();
    expect(screen.getByRole("link", { name: action }).getAttribute("href")).toBe("#/orchestrator/projects");
    const disabled = (name: string) => screen.getByRole("switch", { name }).getAttribute("aria-disabled");
    // Off: it cannot be turned on. On: it can be turned off, before a restart for one.
    expect(disabled("Relecture à l'ouverture d'une pull request sur local")).toBe(String(state === "stopped"));
    expect(disabled(`${security} sur local`)).toBe("false");
  });

  it("says when the rules are not known, by whom they are missing", async () => {
    const client: DataClient = { ...fakeClient(), rules: async () => ({ items: [], missing: ["dev-server-1"] }) };
    const screen = await open(client);
    expect(screen.getByText(/trop ancien pour les règles : dev-server-1/)).toBeTruthy();
    unmountAll();
    const none = await open({ ...fakeClient(), rules: async () => ({ items: [], missing: [] }) });
    expect(none.getByText("Aucun orchestrateur ne gère ce projet")).toBeTruthy();
  });

  it("changes project, and shows an empty one and the problems of a file as text", async () => {
    const user = userEvent.setup();
    const all = rules();
    all[2]!.problems = ["/rules/x: rule_action: <img src=x>"];
    const screen = await open(fakeClient({ rules: all }));
    expect(screen.getByText("/rules/x: rule_action: <img src=x>")).toBeTruthy();
    await choose(user, screen.getByRole("combobox", { name: "Projet" }), "demo-lib");
    expect(await screen.findByText("Aucune règle pour demo-lib")).toBeTruthy();
    expect(location.hash).toBe("#/rules/demo-lib");
  });

  it.each(["#/rules", "#/rules/demo-api", "#/projects/demo-site"])(
    "has no violation that axe can see without a browser on %s",
    async (hash) => {
      const screen = mount(fakeClient(), hash);
      await screen.findAllByRole("link", { name: "Relecteur sécurité" }).catch(() => []);
      expect(await axeViolations()).toEqual([]);
    },
  );
});

describe("the agents and rules of a project", () => {
  it("lists the agents with why they are active, and the rules that start them", async () => {
    const screen = mount(fakeClient(), "#/projects/demo-site");
    const table = await screen.findByRole("region", { name: "Agents de demo-site" });
    const row = within(table).getByRole("rowheader", { name: /Relecteur sécurité/ }).closest("tr")!;
    expect(row.textContent).toContain("Actif dans tout projet");
    expect(within(row).getByRole("link", { name: security })).toBeTruthy();
    const list = screen.getByRole("list", { name: "Règles de demo-site" });
    expect(within(list).getByRole("link", { name: "Relecteur de pull request" })).toBeTruthy();
    const nightlyRow = within(list).getByText(nightly).closest("li")!;
    expect(nightlyRow.textContent).toMatch(/make audit.*Runner.* : activée/s);
    expect(list.textContent).toContain("local : désactivée");
  });

  it("says when the definition is missing or cannot be read", async () => {
    const screen = mount(fakeClient(), "#/projects/demo-lib");
    expect(await screen.findByText(/n'a pas de définition/)).toBeTruthy();
    unmountAll();
    const failing: DataClient = { ...fakeClient(), projectAgents: async () => Promise.reject(new Error("x")) };
    const other = mount(failing, "#/projects/demo-site");
    expect(await other.findByText(/la définition du projet n'a pas pu être lue/)).toBeTruthy();
  });

  it("counts the active rules in the list of projects", async () => {
    const screen = mount(fakeClient(), "#/projects");
    expect((await screen.findByRole("link", { name: /règles de demo-site : 2 actives sur 3/ })).getAttribute("href")).toBe(
      "#/rules/demo-site",
    );
  });
});

describe("the words of a rule", () => {
  it("names its event", () => {
    expect(ruleTrigger({ event: "push", branches: [] })).toBe("Push sur la branche par défaut");
    expect(ruleTrigger({ event: "push", branches: ["main", "release/*"] })).toBe("Push sur main, release/*");
    expect(ruleTrigger({ event: "schedule", at: "03:00", days: ["mon", "thu"], timezone: "UTC" })).toBe(
      "Chaque lundi, jeudi à 03:00 (UTC)",
    );
  });

  it("quotes an argument that is not plain", () => {
    expect(commandText(["sh", "-c", "a && b"])).toBe('sh -c "a && b"');
  });

  it("writes a length of time", () => {
    expect([58, 68, 7500].map(duration)).toEqual(["58 s", "1 min 08 s", "2 h 05 min"]);
  });
});
