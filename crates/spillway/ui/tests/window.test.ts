import { within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createApp, type App } from "vue";

import WindowControls from "../src/components/WindowControls.vue";
import { fakeWindow, type AppWindow } from "../src/data/window";

let app: App;
afterEach(() => {
  app?.unmount();
  document.body.replaceChildren();
  delete document.documentElement.dataset.window;
});

function mount(frame: AppWindow) {
  const root = document.body.appendChild(document.createElement("div"));
  app = createApp(WindowControls, { frame });
  app.mount(root);
  return within(root);
}

const spy = (maximized = false) => ({
  minimize: vi.fn(async () => {}),
  toggleMaximize: vi.fn(async () => {}),
  close: vi.fn(async () => {}),
  isMaximized: vi.fn(async () => maximized),
  setZoom: vi.fn(async () => {}),
  listen: vi.fn(async () => () => {}),
});

describe("the buttons of the window", () => {
  it("ask the window to be reduced, maximized and closed", async () => {
    const user = userEvent.setup();
    const frame = spy();
    const page = mount(frame);
    await user.click(page.getByRole("button", { name: "Réduire la fenêtre" }));
    await user.click(page.getByRole("button", { name: "Agrandir la fenêtre" }));
    await user.click(page.getByRole("button", { name: "Fermer la fenêtre" }));
    expect([frame.minimize, frame.toggleMaximize, frame.close].map((f) => f.mock.calls.length)).toEqual([1, 1, 1]);
  });

  it("say Restore for a window already maximized", async () => {
    const page = mount(spy(true));
    expect(await page.findByRole("button", { name: "Restaurer la fenêtre" })).toBeTruthy();
    expect(page.queryByRole("button", { name: "Agrandir la fenêtre" })).toBeNull();
  });

  it("follow a window maximized or restored by the system, at each new size", async () => {
    const frame = spy();
    const page = mount(frame);
    frame.isMaximized.mockResolvedValue(true);
    window.dispatchEvent(new Event("resize"));
    expect(await page.findByRole("button", { name: "Restaurer la fenêtre" })).toBeTruthy();
  });

  it("keep their press to themselves, so that no dialog takes it for one outside of it", async () => {
    const page = mount(spy());
    const outside = vi.fn();
    document.addEventListener("pointerdown", outside);
    await userEvent.setup().click(page.getByRole("button", { name: "Réduire la fenêtre" }));
    document.removeEventListener("pointerdown", outside);
    expect(outside).not.toHaveBeenCalled();
  });
});

describe("the window of a browser", () => {
  it("only remembers what was asked", async () => {
    const frame = fakeWindow();
    for (const [ask, said] of [
      [frame.minimize, "minimize"],
      [frame.toggleMaximize, "maximize"],
      [frame.toggleMaximize, "restore"],
      [frame.close, "close"],
    ] as const) {
      await ask();
      expect(document.documentElement.dataset.window).toBe(said);
    }
    expect(await frame.isMaximized()).toBe(false);
  });
});
