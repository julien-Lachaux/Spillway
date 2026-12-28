import { screen as page } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient } from "../src/data/client";
import fake from "../src/data/fake.json";
import type { EnvironmentSnapshot } from "../src/data/types";
import { launchedFrom } from "../src/model";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(() => {
  unmountAll();
  vi.useRealTimers();
});

const STEP_MS = 5000;
/** Timers driven by the test, the promises of the view still running. */
function clock() {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
  return { user, pass: (ms: number) => vi.advanceTimersByTimeAsync(ms) };
}

const environments = () => structuredClone(fake.environments) as unknown as EnvironmentSnapshot[];
const hash = "#/workspaces/local%2Fdemo-site-fix-login";

/** The fake workspace `demo-site-fix-login`, changed. */
function withWorkspace(change: object, repository: object = {}) {
  const all = environments();
  const local = all.find((e) => e.name === "local")!;
  Object.assign(local.workspaces!.find((w) => w.slug === "demo-site-fix-login")!, change);
  Object.assign(local.repositories!.find((r) => r.project === "demo-site")!, repository);
  return all;
}

/** The form is a dialog, outside the root of the app. */
async function create(user: ReturnType<typeof userEvent.setup>, branch: string) {
  await user.type(await page.findByRole("textbox", { name: "Branche" }), branch);
  await user.click(page.getByRole("button", { name: "Créer l'atelier" }));
}

const states = (list: HTMLElement) =>
  [...list.querySelectorAll("li")].map((li) => li.querySelector(".state")!.textContent);

describe("the start of a workspace", () => {
  it("shows the three steps, announces each without moving the focus, and ends", async () => {
    const { user, pass } = clock();
    const screen = mount(fakeClient({}, STEP_MS), "#/workspaces/new");
    await create(user, "feat/slow");

    await pass(2500);
    const heading = await screen.findByRole("heading", { level: 1, name: "feat/slow" });
    const list = await screen.findByRole("list", { name: "Démarrage en cours" });
    expect(states(list)).toEqual(["En cours…", "En attente", "En attente"]);
    expect(document.activeElement).toBe(heading);
    expect(await axeViolations()).toEqual([]);

    await pass(STEP_MS);
    expect(await screen.findByText("Démarrage : Démarrage des conteneurs, étape 2 sur 3.")).toBeTruthy();
    expect(states(list)).toEqual(["Terminé", "En cours…", "En attente"]);
    expect(list.querySelector('[aria-current="step"]')!.textContent).toContain("Démarrage des conteneurs");
    expect(document.activeElement).toBe(heading);

    await pass(2 * STEP_MS);
    expect(await screen.findByText("Atelier démarré.")).toBeTruthy();
    expect(screen.queryByRole("list", { name: "Démarrage en cours" })).toBeNull();
    expect(await screen.findByText("Atelier créé.")).toBeTruthy();
  });

  it("shows the step a start failed at, and offers to start again", async () => {
    const { user, pass } = clock();
    const screen = mount(fakeClient({}, STEP_MS), "#/workspaces/new");
    await create(user, "feat/broken");

    await pass(2500);
    await screen.findByRole("heading", { level: 1, name: "feat/broken" });
    await pass(2 * STEP_MS);
    const list = await screen.findByRole("list", { name: "Étapes du démarrage" });
    expect(states(list)).toEqual(["Terminé", "Échec", "En attente"]);
    expect(screen.getByText("Le démarrage a échoué à l'étape : Démarrage des conteneurs.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Relancer le démarrage de demo-site-feat-broken" })).toBeTruthy();
  });

  it("keeps the button that starts again while the start it asked for lasts", async () => {
    const { user, pass } = clock();
    const all = withWorkspace({ state: "stopped", branch: "fix/slow" });
    const screen = mount(fakeClient({ environments: all }, STEP_MS), hash);
    const button = await screen.findByRole("button", { name: "Redémarrer demo-site-fix-login" });
    await user.click(button);
    await pass(2500);
    expect(await screen.findByRole("list", { name: "Démarrage en cours" })).toBeTruthy();
    expect(button.isConnected).toBe(true);
    await pass(3 * STEP_MS);
    expect(await screen.findByText("Atelier demo-site-fix-login démarré.")).toBeTruthy();
    // It runs: it can start again, and the button keeps the focus.
    expect(button.isConnected).toBe(true);
    expect(document.activeElement).toBe(button);
  });

  it("starts a running workspace again, and only one that has an address", async () => {
    const { user, pass } = clock();
    const screen = mount(fakeClient({ environments: withWorkspace({ state: "running", branch: "fix/slow" }) }, STEP_MS), hash);
    await user.click(await screen.findByRole("button", { name: "Redémarrer demo-site-fix-login" }));
    await pass(2500);
    expect(await screen.findByRole("list", { name: "Démarrage en cours" })).toBeTruthy();
    await pass(3 * STEP_MS);
    expect(await screen.findByText("Atelier demo-site-fix-login démarré.")).toBeTruthy();
    unmountAll();

    const without = mount(fakeClient({ environments: withWorkspace({ state: "running", url: null }) }), hash);
    await without.findByRole("heading", { level: 1 });
    expect(without.queryByRole("button", { name: /^Redémarrer/ })).toBeNull();
  });

  it("has one step for a project without a command to start it", async () => {
    const all = withWorkspace({ state: "starting", step: "worktree", url: null }, { has_up_command: false });
    const screen = mount(fakeClient({ environments: all }), hash);
    const list = await screen.findByRole("list", { name: "Démarrage en cours" });
    expect(states(list)).toEqual(["En cours…"]);
  });

  it("has the three steps once past the worktree, without a command to start it", async () => {
    const all = withWorkspace({ state: "starting", step: "containers", url: null }, { has_up_command: false });
    const screen = mount(fakeClient({ environments: all }), hash);
    const list = await screen.findByRole("list", { name: "Démarrage en cours" });
    expect(states(list)).toEqual(["Terminé", "En cours…", "En attente"]);
  });

  it("does not guess the step an older environment does not say", async () => {
    const all = withWorkspace({ state: "starting", step: null });
    const screen = mount(fakeClient({ environments: all }), hash);
    expect(await screen.findByText(/n'indique pas l'étape en cours/)).toBeTruthy();
    expect(screen.queryByRole("list", { name: "Démarrage en cours" })).toBeNull();
  });
});

describe("the runs of a workspace", () => {
  it("knows those labelled for it only", () => {
    expect(launchedFrom({ task: "demo-feat" }, "demo-feat")).toBe(true);
    expect(launchedFrom({ task: "demo-feat@feat" }, "demo-feat")).toBe(true);
    expect(launchedFrom({ task: "demo-feat-two@feat" }, "demo-feat")).toBe(false);
    expect(launchedFrom({ task: "rule nightly" }, "demo-feat")).toBe(false);
  });

  it("lists them by runner", async () => {
    const screen = mount(fakeClient(), hash);
    const table = await screen.findByRole("region", { name: "Runs de dev-server-1" });
    expect(table.textContent).toContain("run-4");
    expect(table.textContent).not.toContain("run-3");
  });

  it("says when the workspace launched none", async () => {
    const client = fakeClient();
    const listRuns = () => Promise.resolve({ items: [], observed_at: null });
    const screen = mount({ ...client, listRuns }, hash);
    expect(await screen.findByText("Aucun run lancé depuis cet atelier.")).toBeTruthy();
  });

  it("does not say there is none when a runner does not answer", async () => {
    const client = fakeClient();
    const screen = mount({ ...client, listRuns: () => Promise.reject(new Error("no")) }, hash);
    expect(await screen.findByText(/Runs inconnus sur/)).toBeTruthy();
    expect(screen.queryByText("Aucun run lancé depuis cet atelier.")).toBeNull();
  });
});
