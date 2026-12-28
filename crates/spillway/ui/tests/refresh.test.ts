import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { fakeClient, type DataClient } from "../src/data/client";
import type { EnvironmentSnapshot, LocalNow, TrackedTask } from "../src/data/types";
import { newer, renewed } from "../src/local";
import { FOLLOW_MS, REFRESH_MS } from "../src/refresh";
import { href } from "../src/route";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

let hidden = false;
beforeEach(() => {
  hidden = false;
  vi.spyOn(document, "hidden", "get").mockImplementation(() => hidden);
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"], shouldAdvanceTime: true });
});
afterEach(() => {
  unmountAll();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

function show(visible: boolean): void {
  hidden = !visible;
  document.dispatchEvent(new Event("visibilitychange"));
}

/** `dev-server-1` answers, until it is cut. */
function cuttable() {
  const client = fakeClient();
  const list = client.listEnvironments;
  let cut = false;
  const read = vi.fn(async (): Promise<EnvironmentSnapshot[]> =>
    (await list()).map((e) => (cut && e.name === "dev-server-1" ? { ...e, status: "stale", reason: "cut" } : e)),
  );
  client.listEnvironments = read;
  return { client, read, cut: () => (cut = true) };
}

async function opened(client: DataClient, hash: string): Promise<void> {
  mount(client, hash);
  await page.findByText("Dernière lecture :");
}

describe("reading the data again", () => {
  it("does not replace what is being approved, unless asked", async () => {
    const client = fakeClient();
    const list = client.approvals;
    let later = false;
    client.approvals = vi.fn(async () => {
      const found = await list();
      return later ? { ...found, items: found.items.slice(1) } : found;
    });
    await opened(client, "#/approvals");
    await expect.poll(() => document.querySelectorAll(".approval").length).toBeGreaterThan(1);
    const count = document.querySelectorAll(".approval").length;
    const before = vi.mocked(client.approvals).mock.calls.length;
    later = true;
    await vi.advanceTimersByTimeAsync(REFRESH_MS * 2);
    expect(client.approvals).toHaveBeenCalledTimes(before);
    expect(document.querySelectorAll(".approval")).toHaveLength(count);
    await userEvent.setup({ advanceTimers: vi.advanceTimersByTime }).click(page.getByRole("button", { name: "Actualiser" }));
    await expect.poll(() => document.querySelectorAll(".approval").length).toBe(count - 1);
  });

  it("sees by itself that a machine went away", async () => {
    const { client, cut } = cuttable();
    await opened(client, "#/environments/dev-server-1");
    expect(document.querySelector(".banner")).toBeNull();
    cut();
    await vi.advanceTimersByTimeAsync(REFRESH_MS);
    await expect.poll(() => document.querySelector(".banner")?.textContent).toContain("dev-server-1");
    // Again and again, not once.
    const { calls } = vi.mocked(client.listEnvironments).mock;
    const before = calls.length;
    await vi.advanceTimersByTimeAsync(REFRESH_MS * 2);
    await expect.poll(() => calls.length).toBe(before + 2);
  });

  it("brings in what has ended meanwhile", async () => {
    const client = fakeClient();
    const notices = client.notices;
    client.notices = async () => ({ items: [], missing: [] });
    await opened(client, "#/notifications");
    expect(page.queryByText(/Run en échec/)).toBeNull();
    client.notices = notices;
    await vi.advanceTimersByTimeAsync(REFRESH_MS);
    expect(await page.findByText(/Run en échec/)).toBeTruthy();
  });

  it("reads nothing while the window is hidden, and at once when it is seen again", async () => {
    const { client, read } = cuttable();
    await opened(client, "#/overview");
    const before = read.mock.calls.length;
    show(false);
    await vi.advanceTimersByTimeAsync(REFRESH_MS * 3);
    expect(read).toHaveBeenCalledTimes(before);
    show(true);
    await expect.poll(() => read.mock.calls.length).toBe(before + 1);
    // Hidden for a moment only: nothing was missed.
    show(false);
    show(true);
    expect(read).toHaveBeenCalledTimes(before + 1);
  });

  it("reads at once when the window comes back after a while, without having been hidden", async () => {
    const { client, read } = cuttable();
    await opened(client, "#/overview");
    const before = read.mock.calls.length;
    window.dispatchEvent(new Event("focus"));
    expect(read).toHaveBeenCalledTimes(before);
    const now = Date.now();
    vi.spyOn(Date, "now").mockReturnValue(now + 31_000);
    // The two events of one return make one reading.
    window.dispatchEvent(new Event("focus"));
    show(true);
    expect(read).toHaveBeenCalledTimes(before + 1);
  });

  it("is asked with a button, which says when it is done", async () => {
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const { client, cut } = cuttable();
    await opened(client, "#/environments/dev-server-1");
    cut();
    const button = page.getByRole("button", { name: "Actualiser" });
    await user.click(button);
    expect(await page.findByText("Données relues.")).toBeTruthy();
    expect(document.querySelector(".banner")?.textContent).toContain("dev-server-1");
    expect(document.activeElement).toBe(button);
    expect(await axeViolations()).toEqual([]);
  });

  it("keeps what is shown and what is typed, without a loading in between", async () => {
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const { client, read } = cuttable();
    await opened(client, "#/configuration/alerts");
    const field = document.querySelector<HTMLInputElement>("main input[type=number]")!;
    await user.clear(field);
    await user.type(field, "42");
    const before = read.mock.calls.length;
    await vi.advanceTimersByTimeAsync(REFRESH_MS);
    await expect.poll(() => read.mock.calls.length).toBe(before + 1);
    await vi.advanceTimersByTimeAsync(10);
    expect(field.isConnected).toBe(true);
    expect(field.value).toBe("42");
    expect(document.activeElement).toBe(field);
  });

  it("reads the journal again too, and keeps its lines meanwhile", async () => {
    const { client } = cuttable();
    const journal = vi.spyOn(client, "journal");
    await opened(client, "#/journal");
    const rows = () => within(document.querySelector("main")!).queryAllByRole("listitem").length;
    await expect.poll(rows).toBeGreaterThan(1);
    const shown = rows();
    let answer = () => {};
    const kept = await fakeClient().journal();
    journal.mockImplementationOnce(() => new Promise((done) => (answer = () => done(kept))));
    await vi.advanceTimersByTimeAsync(REFRESH_MS);
    await expect.poll(() => journal.mock.calls.length).toBe(2);
    expect(rows()).toBe(shown);
    answer();
  });

  it("keeps the data of the last reading when one fails, and says so", async () => {
    const { client, read } = cuttable();
    await opened(client, "#/environments");
    read.mockRejectedValueOnce(new Error("local_data"));
    await vi.advanceTimersByTimeAsync(REFRESH_MS);
    expect(await page.findByText(/Relecture impossible/)).toBeTruthy();
    expect(page.getByText(/La relecture a échoué/).getAttribute("role")).toBe("status");
    expect(page.getAllByText("dev-server-1").length).toBeGreaterThan(0);
    await vi.advanceTimersByTimeAsync(REFRESH_MS);
    await expect.poll(() => page.queryByText(/Relecture impossible/)).toBeNull();
  });
});

describe("following the workstation between two readings", () => {
  /** A client whose workstation says `now` of itself; the lists agree with it. */
  async function followed(change: (task: TrackedTask["task"]) => TrackedTask["task"]) {
    const client = fakeClient();
    const all = (await client.tasks()).items;
    const items = all.filter((t) => t.orchestrator !== "local");
    const mine: TrackedTask = { orchestrator: "local", task: { ...all[0]!.task, id: "mine", title: "Ma tâche", state: "running", waiting_reason: null } };
    let shown = mine;
    client.tasks = vi.fn(async () => ({ items: [shown, ...items], missing: [] }));
    client.localNow = vi.fn(async (): Promise<LocalNow> => ({ workspaces: null, orchestrator: null, tasks: [shown] }));
    return { client, move: () => (shown = { ...mine, task: change(mine.task) }) };
  }
  const bar = () => document.querySelector<HTMLProgressElement>("main progress")!;

  it("shows the progress of a task in seconds, without reading the other environments", async () => {
    const { client, move } = await followed((t) => ({ ...t, progress: { ...t.progress, percent: 77 } }));
    const list = vi.spyOn(client, "listEnvironments");
    await opened(client, href("tasks", "local/mine"));
    const before = list.mock.calls.length;
    const button = document.querySelector<HTMLElement>("main button")!;
    button.focus();
    const scrolled = document.getElementById("content")!;
    scrolled.scrollTop = 120;
    move();
    await vi.advanceTimersByTimeAsync(FOLLOW_MS);
    await expect.poll(() => bar().value).toBe(77);
    expect(list).toHaveBeenCalledTimes(before);
    expect(document.activeElement).toBe(button);
    expect(scrolled.scrollTop).toBe(120);
    expect(page.queryByText("Données relues.")).toBeNull();
    expect(page.queryByText("Lecture en cours…")).toBeNull();
  });

  it("reads everything again once when a task changes state", async () => {
    const { client, move } = await followed((t) => ({ ...t, state: "failed" }));
    const list = vi.spyOn(client, "listEnvironments");
    await opened(client, href("tasks", "local/mine"));
    const before = list.mock.calls.length;
    move();
    await vi.advanceTimersByTimeAsync(FOLLOW_MS);
    await expect.poll(() => bar().dataset.task).toBe("failed");
    await vi.advanceTimersByTimeAsync(FOLLOW_MS * 3);
    expect(list).toHaveBeenCalledTimes(before + 1);
  });

  it("looks at once on the way back to the window, and never while it is hidden", async () => {
    const { client, move } = await followed((t) => ({ ...t, progress: { ...t.progress, percent: 77 } }));
    await opened(client, href("tasks", "local/mine"));
    show(false);
    move();
    await vi.advanceTimersByTimeAsync(FOLLOW_MS * 3);
    expect(client.localNow).not.toHaveBeenCalled();
    show(true);
    await expect.poll(() => bar().value).toBe(77);
    expect(client.localNow).toHaveBeenCalledTimes(1);
  });

  it("goes on after a failure, without a word", async () => {
    const { client } = await followed((t) => t);
    vi.mocked(client.localNow).mockRejectedValueOnce(new Error("local_data"));
    await opened(client, href("tasks", "local/mine"));
    await vi.advanceTimersByTimeAsync(FOLLOW_MS * 2);
    expect(client.localNow).toHaveBeenCalledTimes(2);
    expect(page.queryByText(/Relecture impossible/)).toBeNull();
  });

  it("drops an answer older than a reading of everything", async () => {
    const { client, move } = await followed((t) => ({ ...t, progress: { ...t.progress, percent: 77 } }));
    await opened(client, href("tasks", "local/mine"));
    const old = await client.localNow();
    let answer = () => {};
    vi.mocked(client.localNow).mockImplementationOnce(() => new Promise((done) => (answer = () => done(old))));
    await vi.advanceTimersByTimeAsync(FOLLOW_MS);
    move();
    await userEvent.setup({ advanceTimers: vi.advanceTimersByTime }).click(page.getByRole("button", { name: "Actualiser" }));
    await expect.poll(() => bar().value).toBe(77);
    answer();
    await vi.advanceTimersByTimeAsync(10);
    expect(bar().value).toBe(77);
  });

  it("tells what moved from what only goes on", async () => {
    const client = fakeClient();
    const environments = (await client.listEnvironments()).map((e, i) => (i === 0 ? { ...e, name: "local" } : e));
    const first = (await client.orchestrators())[0]!;
    const shown = { environments, tasks: await client.tasks(), orchestrators: [{ ...first, environment: "local", state: "stopped" as const }] };
    const nothing: LocalNow = { workspaces: null, orchestrator: null, tasks: null };
    expect(newer(nothing, shown)).toEqual({ moved: false });
    const started = { ...shown.orchestrators[0]!, state: "running" as const };
    expect(newer({ ...nothing, orchestrator: started }, shown)).toEqual({ moved: true, orchestrators: [started] });
    const workspace = (await client.listEnvironments()).flatMap((e) => e.workspaces ?? [])[0]!;
    const at = (workspaces: LocalNow["workspaces"]) => ({ ...shown, environments: [{ ...environments[0]!, workspaces }] });
    const other = { ...workspace, containers: { running: 9, total: 9 } };
    expect(newer({ ...nothing, workspaces: [other] }, at([workspace])).moved).toBe(false);
    expect(newer({ ...nothing, workspaces: [] }, at([workspace])).moved).toBe(true);
  });
});

describe("reading the settings again", () => {
  /** A provider written in a file outside the application. */
  function growing() {
    const client = fakeClient();
    const read = client.configuration;
    let more = false;
    client.configuration = vi.fn(async () => {
      const found = await read();
      const one = { provider: "new-provider", environment: "local", configured: true, responds: null };
      return more ? { ...found, providers: [...found.providers, one] } : found;
    });
    return { client, grow: () => (more = true) };
  }

  it("shows a new provider by itself while the configuration is looked at", async () => {
    const { client, grow } = growing();
    await opened(client, "#/configuration/providers");
    grow();
    await vi.advanceTimersByTimeAsync(REFRESH_MS);
    expect(await page.findByText("new-provider")).toBeTruthy();
  });

  it("asks the providers from another screen only when the operator does", async () => {
    const { client } = growing();
    await opened(client, "#/overview");
    const before = vi.mocked(client.configuration).mock.calls.length;
    await vi.advanceTimersByTimeAsync(REFRESH_MS);
    expect(client.configuration).toHaveBeenCalledTimes(before);
    await userEvent.setup({ advanceTimers: vi.advanceTimersByTime }).click(page.getByRole("button", { name: "Actualiser" }));
    await expect.poll(() => vi.mocked(client.configuration).mock.calls.length).toBe(before + 1);
  });

  it("keeps what a test of a provider said, and a threshold being typed", async () => {
    const before = await fakeClient().configuration();
    const one = { provider: "p", environment: "local", configured: true, responds: null };
    const tested = { ...before, providers: [{ ...one, responds: true }] };
    expect(renewed(tested, { ...before, providers: [one] })).toBe(tested);
    expect(renewed(tested, { ...before, providers: [{ ...one, configured: false }] }).providers[0]!.responds).toBeNull();

    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const { client, grow } = growing();
    await opened(client, "#/configuration/alerts");
    const field = document.querySelector<HTMLInputElement>("main input[type=number]")!;
    await user.clear(field);
    await user.type(field, "42");
    grow();
    const asked = vi.mocked(client.configuration).mock.calls.length;
    await vi.advanceTimersByTimeAsync(REFRESH_MS);
    await expect.poll(() => vi.mocked(client.configuration).mock.calls.length).toBe(asked + 1);
    await vi.advanceTimersByTimeAsync(10);
    expect(field.value).toBe("42");
    expect(document.activeElement).toBe(field);
  });
});
