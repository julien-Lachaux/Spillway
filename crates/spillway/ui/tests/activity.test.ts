import { within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { fakeClient } from "../src/data/client";
import fake from "../src/data/fake.json";
import type { EnvironmentSnapshot, Issue, Journal, JournalLine } from "../src/data/types";
import { describe as words, groupedName, journalLevel, journalLines } from "../src/model";
import { axeViolations } from "./axe";
import { choose, mount, unmountAll } from "./mount";

afterEach(unmountAll);

const fakeEnvironments = fake.environments as unknown as EnvironmentSnapshot[];
const repository = fakeEnvironments.flatMap((e) => e.repositories ?? [])[0]!;

const lines: JournalLine[] = [
  { environment: "local", at: "2026-12-23T08:00:00Z", entry: { event: "start", id: "a", at: "2026-12-23T08:00:00Z", task: "t-1", project: "demo-site", level: 2, model: "m", agent: "dev-front" } },
  { environment: "local", at: "2026-12-23T09:00:00Z", entry: { event: "finish", id: "a", at: "2026-12-23T09:00:00Z", outcome: "quota", attempts: 1 } },
  { environment: "dev-server-1", at: "2026-12-23T09:00:00Z", entry: { event: "finish", id: "a", at: "2026-12-23T09:00:00Z", outcome: "done", attempts: 1 } },
];

describe("the overview", () => {
  it("leads to a new workspace and a new task, and shows each project's orchestrator", async () => {
    const screen = mount(fakeClient(), "#/overview");
    const link = (name: string) => screen.findByRole("link", { name });
    expect((await link("Nouvel atelier")).getAttribute("href")).toBe("#/workspaces/new");
    expect((await link("Nouvelle tâche")).getAttribute("href")).toBe("#/tasks/new");
    const section = screen.getByRole("region", { name: "Orchestrateur" });
    expect(within(section).getByRole("link", { name: "demo-site" })).toBeTruthy();
    expect(within(section).getByText("1 en cours · 1 à publier · 1 en échec")).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
  });
});

describe("the journal", () => {
  it("gives an attempt's later lines its task, project and agent, per environment", () => {
    const [, finish, other] = journalLines(lines);
    expect(finish).toMatchObject({ task: "t-1", project: "demo-site", agent: "dev-front", level: "warning" });
    expect(other).toMatchObject({ task: null, project: null, agent: null, level: "ok" });
  });

  it("reads how an attempt or a review ended as a severity", () => {
    const at = { id: "a", at: "" };
    expect(journalLevel({ ...at, event: "finish", outcome: "gave-up", attempts: 3 })).toBe("danger");
    expect(journalLevel({ ...at, event: "review", verdict: "changes", reviewer: "r" })).toBe("warning");
    expect(journalLevel({ ...at, event: "approve", task: "t", level: 5, by: "operator" })).toBe("info");
  });

  it("filters by project and severity, leads to the task, and clears the filters", async () => {
    const user = userEvent.setup();
    const client = { ...fakeClient(), journal: async () => ({ items: lines, missing: [], unreadable: [] }) };
    const screen = mount(client, "#/journal");
    await screen.findByText("3 événements");
    await choose(user, screen.getByRole("combobox", { name: "Projet" }), "demo-site");
    expect(screen.getByText("2 événements")).toBeTruthy();
    expect(screen.getAllByRole("link", { name: "Ouvrir la tâche Add a search field" })[0]!.getAttribute("href")).toBe("#/tasks/local%2Ft-1");
    await choose(user, screen.getByRole("combobox", { name: "Gravité" }), "Erreur");
    await user.click(screen.getByRole("button", { name: "Effacer les filtres" }));
    expect(screen.getByText("3 événements")).toBeTruthy();
    expect(document.activeElement).toBe(screen.getByRole("combobox", { name: "Environnement" }));
    expect(await axeViolations()).toEqual([]);
  });
});

describe("a project of a group in the journal", () => {
  const environments = fakeEnvironments.map((e) => ({ ...e, repositories: e.name === "local" ? [{ ...repository, project: "shop/demo-site" }] : [] }));
  const added: JournalLine = { environment: "local", at: "2026-12-23T07:00:00Z", event: { type: "project-added", project: "shop/demo-site" } };

  it("has one name in the filter, whoever tells the line", async () => {
    const user = userEvent.setup();
    const client = {
      ...fakeClient(),
      listEnvironments: async () => environments,
      journal: async () => ({ items: [...lines, added], missing: [], unreadable: [] }),
    };
    const screen = mount(client, "#/journal");
    await screen.findByText("4 événements");
    await choose(user, screen.getByRole("combobox", { name: "Projet" }), "shop/demo-site");
    expect(screen.getByText("3 événements")).toBeTruthy();
  });

  it("keeps the name it was given when two groups have it", () => {
    const held = (name: string, ...projects: string[]) =>
      ({ ...environments[0]!, name, repositories: projects.map((project) => ({ ...repository, project })) });
    expect(groupedName("demo", "one", [held("one", "a/demo", "b/demo")])).toBe("demo");
    expect(groupedName("demo", "one", [held("one", "a/demo"), held("two", "b/demo")])).toBe("a/demo");
    expect(groupedName("demo", "one", [held("one"), held("two", "b/demo")])).toBe("b/demo");
    expect(groupedName("gone", "one", [held("one", "a/demo")])).toBe("gone");
  });
});

describe("a journal that cannot be read in full", () => {
  const opened = (journal: Partial<Journal>) => {
    const client = { ...fakeClient(), journal: async () => ({ items: [], missing: [], unreadable: [], ...journal }) };
    return mount(client, "#/journal");
  };

  it("says how many lines are unreadable, and where, beside those it shows", async () => {
    const unreadable = [
      { environment: "local", lines: 3 },
      { environment: "dev-server-1", lines: 1 },
    ];
    const screen = opened({ items: lines, unreadable });
    expect((await screen.findByText(/local : 3 lignes, dev-server-1 : 1 ligne\./)).textContent).toContain("illisibles");
    expect(screen.getByText("3 événements")).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
  });

  it("is said to be empty only when it is", async () => {
    let screen = opened({ unreadable: [{ environment: "local", lines: 2 }] });
    expect(await screen.findByText("Aucun événement n'a pu être lu.")).toBeTruthy();
    expect(screen.queryByText("Le journal est vide.")).toBeNull();
    unmountAll();
    screen = opened({ missing: ["local"] });
    expect(await screen.findByText("Aucun événement n'a pu être lu.")).toBeTruthy();
    unmountAll();
    screen = opened({});
    expect(await screen.findByText("Le journal est vide.")).toBeTruthy();
  });
});

describe("a refused deploy key", () => {
  it("is worded with the way to its project", () => {
    const issue = { id: "i", severity: "warning", environment: "local", named: true, read: false, type: "key-revoked", project: "demo-api" } as Issue;
    expect(words(issue)).toEqual({
      title: "Clé de déploiement révoquée : demo-api",
      detail: "Sur local, les échanges avec GitHub échoueront.",
      href: "#/projects/demo-api",
    });
  });
});
