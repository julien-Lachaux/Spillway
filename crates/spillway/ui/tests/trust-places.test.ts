import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createApp, h, nextTick, reactive, type App } from "vue";

import { performKey } from "../src/actions";
import TrustButton from "../src/components/TrustButton.vue";
import { fakeClient, type DataClient } from "../src/data/client";
import fake from "../src/data/fake.json";
import type { EnvironmentSnapshot, Isolation, Repository, TrackedTask } from "../src/data/types";
import { asked, identityOf, isolationPlace, isTrusted, refusedAt, type Place } from "../src/trust";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

const api = "github.com/acme/demo-api";
const add = { name: `Déclarer fiable… ${api} sur dev-server-1` };
const snapshots = () => structuredClone(fake.environments) as unknown as EnvironmentSnapshot[];
const waiting = (change: Partial<TrackedTask["task"]> = {}): TrackedTask => {
  const found = structuredClone(fake.tasks.find((t) => t.task.id === "t-4")) as unknown as TrackedTask;
  const why = "dev-server-1: demo-api is not trusted on this environment: set `agents.isolation`";
  const log = [{ at: "2026-12-23T07:30:05Z", message: why }];
  return { ...found, task: { ...found.task, level: 2, waiting_reason: "operator", log, ...change } };
};
const place = (isolation_required?: Repository["isolation_required"], status = "ok"): Place => {
  const environment = { ...snapshots().find((e) => e.name === "dev-server-1")!, status } as Place["environment"];
  const repository = environment.repositories!.find((r) => r.project === "demo-api")!;
  return { environment, repository: { ...repository, isolation_required } };
};
/** The same client, whose clones say another mode. */
const inMode = (mode: Isolation): DataClient => {
  const client = fakeClient({ tasks: [waiting()] });
  return { ...client, projectAgents: async (e, p) => ({ ...(await client.projectAgents(e, p)), mode }) };
};

async function confirm(user: ReturnType<typeof userEvent.setup>) {
  const dialog = within(await page.findByRole("dialog"));
  await user.click(dialog.getByRole("checkbox"));
  await user.type(dialog.getByLabelText("Phrase secrète de la clé opérateur"), "made up{Enter}");
  await vi.waitFor(() => expect(page.queryByRole("dialog")).toBeNull());
}

describe("what the environments say of a repository", () => {
  it("names it as their list does, and never guesses its trust", () => {
    expect(identityOf(place().repository)).toBe(api);
    expect(identityOf({ ...place().repository, forge: "git.example.com", remote: "gitlab/a/b/c" })).toBe("git.example.com/a/b/c");
    expect(isTrusted(place().repository)).toBeNull();
    expect(isTrusted(place("always").repository)).toBe(false);
    expect(isTrusted(place("top_level").repository)).toBe(true);
    expect(asked(place(), null)).toEqual({ repository: api, project: "demo-api", trusted: false, mode: null });
  });

  it("refuses agents only where it is known", () => {
    expect(refusedAt([place("always")], "standard")).toHaveLength(1);
    expect(refusedAt([place("always")], "sandbox")).toEqual([]);
    expect(refusedAt([place("always")], null)).toEqual([]);
    expect(refusedAt([place("never"), place(), place("always", "stale")], "standard")).toEqual([]);
  });

  it("finds the clone a task waits for, and nothing for another wait", () => {
    const at = (message: string) => ({ log: [{ at: "2026-12-23T07:30:05Z", message }] });
    expect(isolationPlace(waiting(), snapshots())?.repository.project).toBe("demo-api");
    for (const other of [
      waiting({ waiting_reason: "limit" }),
      waiting({ state: "running" }),
      waiting({ log: [] }),
      waiting(at("dev-server-1 does not tell which Spillway version the project pins")),
      waiting(at("dev-server-1: approval_required: workspace.up waits for the operator")),
      waiting(at("elsewhere: demo-api is not trusted: set `agents.isolation`")),
      waiting({ project: "demo-lib" }),
    ]) {
      expect(isolationPlace(other, snapshots())).toBeNull();
    }
    // Two clones of that name: which one is not known.
    const twice = snapshots();
    const there = twice.find((e) => e.name === "dev-server-1")!.repositories!;
    there.push({ ...there.find((r) => r.project === "demo-api")!, project: "tools/demo-api" });
    expect(isolationPlace(waiting(), twice)).toBeNull();
  });
});

describe("the page of a project", () => {
  it("says where no agent starts, and trusts the repository from there", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const change = vi.spyOn(client, "changeTrust");
    const screen = mount(client, "#/projects/demo-api");
    expect(await screen.findByText("Aucun agent ne démarre sur dev-server-1")).toBeTruthy();
    const line = (name: string) => screen.getAllByRole("link", { name }).find((link) => link.closest("li"))!.closest("li")!.textContent;
    expect(line("dev-server-1")).toContain("Non fiable · aucun agent");
    // Silent: what was read last, and nothing to do.
    expect(line("dev-server-2")).not.toContain("Déclarer fiable");
    expect(await axeViolations()).toEqual([]);
    await user.click(screen.getAllByRole("button", add)[0]!);
    await confirm(user);
    expect(change).toHaveBeenCalledWith("dev-server-1", api, true, "made up");
    await vi.waitFor(() => expect(screen.queryByText(/Aucun agent ne démarre/)).toBeNull());
    await vi.waitFor(() => expect(document.activeElement).toBe(screen.getByRole("heading", { level: 1 })));
  });

  it("leads to the mode of the agents", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/projects/demo-api");
    await user.click(await screen.findByRole("button", { name: "Changer le mode des agents" }));
    expect(document.activeElement?.getAttribute("aria-haspopup")).toBe("dialog");
    expect(document.activeElement?.textContent).toContain("Changer");
  });

  it("raises nothing for isolated agents, which may still be trusted", async () => {
    const screen = mount(inMode("sandbox"), "#/projects/demo-api");
    expect((await screen.findAllByText("Non fiable · agents isolés")).length).toBeGreaterThan(0);
    expect(screen.queryByText(/Aucun agent ne démarre/)).toBeNull();
    expect(screen.getAllByRole("button", add)).toHaveLength(1);
  });
});

describe("the confirmation, once open", () => {
  let app: App | undefined;
  afterEach(() => app?.unmount());

  it("stays about the repository that was read when the task waits for another one", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const change = vi.spyOn(client, "changeTrust");
    const other = place("always");
    other.environment = { ...other.environment, name: "dev-server-3" };
    other.repository = { ...other.repository, remote: "github/other/demo-api" };
    const given = reactive({ client, place: place("always"), mode: "standard" as const, tone: "primary" as const });
    app = createApp({ render: () => h(TrustButton, given) });
    app.provide(performKey, async (action: () => Promise<void>) => action());
    app.mount(document.body.appendChild(document.createElement("div")));
    await user.click(page.getByRole("button", add));
    await user.click(within(await page.findByRole("dialog")).getByRole("checkbox"));
    given.place = other;
    await nextTick();
    expect(page.getByRole("dialog").textContent).toContain(api);
    await user.type(page.getByLabelText("Phrase secrète de la clé opérateur"), "made up{Enter}");
    expect(change).toHaveBeenCalledWith("dev-server-1", api, true, "made up");
  });
});

describe("a task that waits for isolation", () => {
  const route = "#/tasks/local%2Ft-4";

  it("says why, and that it goes on alone once the repository is trusted", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient({ tasks: [waiting()] }), route);
    expect(await screen.findByText("En attente de votre décision : isolation exigée")).toBeTruthy();
    const mode = screen.getByRole("link", { name: "Changer le mode des agents de demo-api" });
    expect(mode.getAttribute("href")).toBe("#/projects/demo-api");
    expect(await axeViolations()).toEqual([]);
    await user.click(screen.getByRole("button", add));
    await confirm(user);
    expect(await screen.findByText("La tâche va reprendre")).toBeTruthy();
    expect(screen.queryByRole("button", add)).toBeNull();
  });

  it("offers isolation alone for a task at the highest level of a trusted repository", async () => {
    const client = fakeClient({ tasks: [waiting({ level: 5 })] });
    await client.changeTrust("dev-server-1", api, true, "made up");
    const screen = mount(client, route);
    expect(await screen.findByText(/dev-server-1 est une machine partagée/)).toBeTruthy();
    expect(screen.queryByRole("button", add)).toBeNull();
    expect(screen.getByRole("link", { name: /Changer le mode des agents/ })).toBeTruthy();
  });

  it("keeps the general words for another wait, even on a trusted repository", async () => {
    const log = [{ at: "2026-12-23T07:30:05Z", message: "dev-server-1: approval_required: workspace.up" }];
    const client = fakeClient({ tasks: [waiting({ log })] });
    await client.changeTrust("dev-server-1", api, true, "made up");
    const screen = mount(client, route);
    expect(await screen.findByText("La tâche attend")).toBeTruthy();
    expect(screen.queryByText("La tâche va reprendre")).toBeNull();
  });

  it("says that it goes on when its agents are now isolated", async () => {
    const screen = mount(inMode("container"), route);
    expect(await screen.findByText("La tâche va reprendre")).toBeTruthy();
  });
});
