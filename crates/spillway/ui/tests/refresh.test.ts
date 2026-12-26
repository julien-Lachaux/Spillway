import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { fakeClient, type DataClient } from "../src/data/client";
import type { EnvironmentSnapshot } from "../src/data/types";
import { REFRESH_MS } from "../src/refresh";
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
