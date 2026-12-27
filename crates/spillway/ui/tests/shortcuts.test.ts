import { afterEach, describe, expect, it, vi } from "vitest";
import { createApp, h } from "vue";

import { defaultKeys } from "../src/keys";
import { useShortcuts } from "../src/shortcuts";

let app: ReturnType<typeof createApp>;
afterEach(() => {
  app.unmount();
  document.body.replaceChildren();
});

function listen(enabled = true) {
  const called = {
    palette: vi.fn(),
    help: vi.fn(),
    contextHelp: vi.fn(),
    back: vi.fn(),
    forward: vi.fn(),
    refresh: vi.fn(),
    sidebar: vi.fn(),
  };
  app = createApp({
    setup() {
      useShortcuts({ enabled: () => enabled, keys: () => defaultKeys, ...called });
      return () => h("div");
    },
  });
  app.mount(document.createElement("div"));
  return called;
}

/** Whether the key was taken from the window. */
const press = (key: string, more: KeyboardEventInit = {}, from: Element = document.body) =>
  !from.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...more }));

const add = (html: string) => {
  document.body.insertAdjacentHTML("beforeend", html);
  return document.body.lastElementChild!;
};

describe("the keys that go back, forward and read again", () => {
  const ways = [
    ["ArrowLeft", { altKey: true }, "back"],
    ["ArrowRight", { altKey: true }, "forward"],
    ["F5", {}, "refresh"],
  ] as const;

  it.each(ways)("%s acts, from a field too and without single keys", (key, more, action) => {
    const called = listen(false);
    expect(press(key, more, add("<input />"))).toBe(true);
    expect(called[action]).toHaveBeenCalledTimes(1);
  });

  it.each(ways)("%s is left alone with another modifier, and in a dialog", (key, more, action) => {
    const called = listen();
    for (const other of [{ ctrlKey: true }, { shiftKey: true }, { metaKey: true }]) {
      expect(press(key, { ...more, ...other })).toBe(false);
    }
    expect(press(key, more, add('<div role="dialog"></div>'))).toBe(false);
    expect(called[action]).not.toHaveBeenCalled();
  });

  it("hides and shows the menu with Ctrl B, from a field too", () => {
    const called = listen(false);
    expect(press("b", { ctrlKey: true }, add("<input />"))).toBe(true);
    expect(press("b")).toBe(false);
    expect(press("b", { ctrlKey: true, shiftKey: true })).toBe(false);
    expect(called.sidebar).toHaveBeenCalledTimes(1);
  });

  it("leaves the arrows alone without Alt", () => {
    const called = listen();
    expect(press("ArrowLeft")).toBe(false);
    expect(called.back).not.toHaveBeenCalled();
  });
});
