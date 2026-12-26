import { waitFor } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient } from "../src/data/client";
import { CommandFailure } from "../src/failure";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(() => {
  unmountAll();
  vi.restoreAllMocks();
});

const hash = "#/configuration/notifications";

describe("the notifications of the system", () => {
  it("saves one choice and keeps the others", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const screen = mount(client, hash);
    const before = (await client.configuration()).notifications;
    const merged = await screen.findByRole("switch", { name: "Une PR est fusionnée et son atelier supprimé" });
    expect(merged.getAttribute("aria-checked")).toBe("false");
    await user.click(merged);
    await waitFor(() => expect(merged.getAttribute("aria-checked")).toBe("true"));
    expect((await client.configuration()).notifications).toEqual({ ...before, pull_request_merged: true });
    expect(await axeViolations()).toEqual([]);
  });

  it("offers neither the icon nor the background where the desktop has no notification area", async () => {
    const user = userEvent.setup();
    const client = { ...fakeClient(), desktop: async () => ({ tray: false, paused: false }) };
    const screen = mount(client, hash);
    const icon = await screen.findByRole("switch", { name: "Afficher l'icône dans la zone de notification" });
    await waitFor(() => expect(icon.getAttribute("aria-disabled")).toBe("true"));
    const background = screen.getByRole("switch", { name: /^Rester en arrière-plan/ });
    expect(background.getAttribute("aria-disabled")).toBe("true");
    expect(screen.queryByRole("img", { name: /^Aperçu du menu/ })).toBeNull();
    await user.click(icon);
    expect((await client.configuration()).notifications.tray).toBe(true);
  });

  it("says why a test did not leave", async () => {
    const user = userEvent.setup();
    const testNotification = () => Promise.reject(new CommandFailure("notification_failed", "no server"));
    const screen = mount({ ...fakeClient(), testNotification }, hash);
    await user.click(await screen.findByRole("button", { name: "Tester une notification" }));
    expect((await screen.findByRole("alert")).textContent).toContain("n'a pas pris la notification");
    expect(document.body.textContent).toContain("no server");
  });

  it("reads again when the window comes back after a while, and keeps what it shows on a failure", async () => {
    const client = fakeClient();
    const attention = vi.fn(client.attention);
    const screen = mount({ ...client, attention }, hash);
    await screen.findByRole("switch", { name: "Une tâche se termine" });
    window.dispatchEvent(new Event("focus"));
    expect(attention).toHaveBeenCalledTimes(1);
    const now = Date.now();
    vi.spyOn(Date, "now").mockReturnValue(now + 60_000);
    attention.mockRejectedValueOnce(new Error("offline"));
    window.dispatchEvent(new Event("focus"));
    expect(attention).toHaveBeenCalledTimes(2);
    await Promise.resolve();
    expect(screen.getByRole("switch", { name: "Une tâche se termine" })).toBeTruthy();
  });
});
