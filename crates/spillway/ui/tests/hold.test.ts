// The long press that guards a deletion, before its confirmation.
import userEvent from "@testing-library/user-event";
import { fireEvent, screen as page, within } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { nextTick } from "vue";

import { fakeClient } from "../src/data/client";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(() => {
  vi.useRealTimers();
  unmountAll();
});

const remove = "Supprimer l'atelier";
const clean = "#/workspaces/local%2Fdemo-site-fix-login";
const dialog = () => page.queryByRole("alertdialog");
const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));

async function open() {
  const user = userEvent.setup();
  const screen = mount(fakeClient(), clean);
  const button = await screen.findByRole("button", { name: remove });
  return { user, screen, button };
}

describe("a delete button", () => {
  it("says to hold on a short press, and asks nothing", async () => {
    const { user, screen, button } = await open();
    await user.click(button);
    expect(await screen.findByText("Maintenez le bouton appuyé pour supprimer.")).toBeTruthy();
    button.focus();
    await user.keyboard("[Enter]");
    await user.keyboard("[Space]");
    await wait(800);
    expect(dialog()).toBeNull();
    expect(await axeViolations()).toEqual([]);
  });

  it.each(["Enter", "Space"])("asks for a confirmation once %s was held", async (key) => {
    const { user, screen, button } = await open();
    button.focus();
    await user.keyboard(`[${key}>]`);
    expect(screen.getByText("Maintenez pour supprimer…")).toBeTruthy();
    const asked = await page.findByRole("alertdialog", {}, { timeout: 2000 });
    const cancel = within(asked).getByRole("button", { name: "Annuler" });
    await expect.poll(() => document.activeElement).toBe(cancel);
    // The key is still down: its repetition must not answer the question.
    expect(fireEvent.keyDown(cancel, { key: "Enter", repeat: true })).toBe(false);
    await user.keyboard(`[/${key}]`);
    expect(dialog()).not.toBeNull();
    await user.click(cancel);
    await expect.poll(() => document.activeElement).toBe(button);
  });

  it("asks once the pointer was held, and not when it leaves first", async () => {
    const { screen, button } = await open();
    await fireEvent.pointerDown(button, { button: 0 });
    await fireEvent.pointerLeave(button);
    expect(await screen.findByText("Suppression annulée : relâché trop tôt.")).toBeTruthy();
    await wait(800);
    expect(dialog()).toBeNull();
    await fireEvent.pointerDown(button, { button: 0 });
    expect(await page.findByRole("alertdialog", {}, { timeout: 2000 })).toBeTruthy();
  });

  it("asks after 600 ms, not before", async () => {
    const { button } = await open();
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    await fireEvent.pointerDown(button, { button: 0 });
    vi.advanceTimersByTime(599);
    await nextTick();
    expect(dialog()).toBeNull();
    vi.advanceTimersByTime(1);
    await nextTick();
    expect(dialog()).not.toBeNull();
  });

  it("asks at once when assistive technology activates it, without any key or pointer", async () => {
    const { button } = await open();
    await fireEvent.click(button, { detail: 0 });
    expect(await page.findByRole("alertdialog")).toBeTruthy();
  });
});

describe("an action under way", () => {
  it("is announced until it ends", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    let finish = () => {};
    client.retryTask = () => new Promise<void>((done) => (finish = done));
    const screen = mount(client, "#/tasks/local%2Ft-2");
    await user.click(await screen.findByRole("button", { name: "Relancer la tâche" }));
    const pending = await screen.findByText("En cours : Relancer la tâche…");
    expect(pending.getAttribute("role")).toBe("status");
    finish();
    await expect.poll(() => screen.queryByText("En cours : Relancer la tâche…")).toBeNull();
  });
});
