import userEvent from "@testing-library/user-event";
import { screen as page } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient } from "../src/data/client";
import fake from "../src/data/fake.json";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

const overview = () => screenReady(mount(fakeClient(), "#/overview"));
async function screenReady(screen: ReturnType<typeof mount>) {
  await screen.findByRole("list", { name: "Indicateurs" });
  return screen;
}

describe("the alert thresholds", () => {
  it("are those of the configuration on the curves", async () => {
    const configuration = { ...fake.configuration, thresholds: { cpu: 7, memory: 9 } };
    const screen = await screenReady(mount(fakeClient({ configuration } as never), "#/overview"));
    expect((await screen.findAllByText(/seuil 7 %/)).length).toBeGreaterThan(0);
    expect(screen.queryByText(/seuil 85 %/)).toBeNull();
  }, 20_000);
});

describe("the runs tile", () => {
  it("says the runs are unknown when no runner answers", async () => {
    const client = fakeClient();
    client.listRuns = () => Promise.reject(new Error("unreachable"));
    const screen = await screenReady(mount(client, "#/overview"));
    expect(await screen.findByText("Inconnus")).toBeTruthy();
  });
});

describe("the shortcuts and dialogs", () => {
  it("do not leave the screen from an open confirmation", async () => {
    const user = userEvent.setup();
    const hash = "#/workspaces/local%2Fdemo-site-fix-login";
    const screen = mount(fakeClient(), hash);
    // A deletion asks only after a long press.
    (await screen.findByRole("button", { name: "Supprimer l'atelier" })).focus();
    await user.keyboard("[Enter>]");
    await page.findByRole("alertdialog", {}, { timeout: 2000 });
    await user.keyboard("[/Enter]");
    await user.keyboard("ga");
    expect(location.hash).toBe(hash);
  });
});

describe("the task instructions", () => {
  it("can be reached and scrolled by keyboard", async () => {
    const screen = mount(fakeClient(), "#/tasks/local%2Ft-1");
    await screen.findByRole("heading", { name: "Avancement" });
    const block = document.querySelector("pre.log")!;
    expect(block.getAttribute("tabindex")).toBe("0");
    expect(block.getAttribute("aria-labelledby")).toBe("task-instructions");
  });
});

describe("what fails or is done", () => {
  it("shows why a notification could not be marked as read", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    client.markRead = () => Promise.reject(new Error("local_data"));
    const screen = await screenReady(mount(client, "#/overview"));
    const [button] = await screen.findAllByRole("button", { name: /^Marquer comme lu :/ });
    await user.click(button!);
    expect((await screen.findByRole("alert")).textContent).toContain("local_data");
  });

  it("reads the data again after a failed action", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    client.retryTask = () => Promise.reject(new Error("unreachable"));
    const read = vi.spyOn(client, "listEnvironments");
    const screen = mount(client, "#/tasks/local%2Ft-2");
    await user.click(await screen.findByRole("button", { name: "Relancer la tâche" }));
    expect((await screen.findByRole("alert")).textContent).toContain("unreachable");
    expect(read).toHaveBeenCalledTimes(2);
  });

  it("announces an action for a few seconds only, on whatever screen follows", async () => {
    const user = userEvent.setup();
    const screen = await overview();
    const [button] = await screen.findAllByRole("button", { name: /^Marquer comme lu :/ });
    await user.click(button!);
    await screen.findByText(/marquée comme lue/i);
    location.hash = "#/journal";
    await screen.findByRole("heading", { level: 1, name: "Journal" });
    expect(screen.getByText(/marquée comme lue/i)).toBeTruthy();
    await expect.poll(() => screen.queryByText(/marquée comme lue/i), { timeout: 8000 }).toBeNull();
  }, 20_000);
});
