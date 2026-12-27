import { effectScope } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { DEFAULT, fit, ICONS, MAX, MIN, useSidebar } from "../src/sidebar";

const KEY = "spillway.sidebar.width";
const scopes: ReturnType<typeof effectScope>[] = [];
const use = () => {
  const scope = effectScope();
  scopes.push(scope);
  return scope.run(useSidebar)!;
};
const key = (sidebar: ReturnType<typeof useSidebar>, name: string, more: KeyboardEventInit = {}) => {
  const event = new KeyboardEvent("keydown", { key: name, cancelable: true, ...more });
  sidebar.resizeKey(event);
  return event.defaultPrevented;
};

beforeEach(() => localStorage.clear());
afterEach(() => {
  scopes.splice(0).forEach((scope) => scope.stop());
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  localStorage.clear();
});

describe("the width asked for", () => {
  it.each([
    [0, ICONS],
    [129, ICONS],
    [130, MIN],
    [200.4, 200],
    [500, MAX],
  ])("%s gives %s", (asked, given) => expect(fit(asked)).toBe(given));
});

describe("the width of the sidebar", () => {
  it("is the default the first time", () => {
    expect(use().width.value).toBe(DEFAULT);
  });

  it("is found again as it was left", () => {
    use().width.value = 250;
    expect(use().width.value).toBe(250);
    expect(localStorage.getItem(KEY)).toBe("250");
  });

  it("starts on the icons for who had folded it before", () => {
    localStorage.setItem("spillway.sidebar.folded", "true");
    expect(use().folded.value).toBe(true);
  });

  it.each(["<b>wide</b>", "1e9", "-4", "", "99999"])("is the default when %j was kept", (value) => {
    localStorage.setItem(KEY, value);
    expect(use().width.value).toBe(DEFAULT);
  });

  it("still changes when nothing can be read or kept", () => {
    const refused = () => {
      throw new DOMException("refused", "SecurityError");
    };
    vi.spyOn(Storage.prototype, "getItem").mockImplementation(refused);
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(refused);
    const sidebar = use();
    expect(sidebar.width.value).toBe(DEFAULT);
    sidebar.width.value = ICONS;
    expect(sidebar.width.value).toBe(ICONS);
  });

  it("starts on the icons in a narrow window, and keeps nothing chosen there", () => {
    vi.stubGlobal("matchMedia", () => ({ matches: true, addEventListener() {}, removeEventListener() {} }));
    const sidebar = use();
    expect(sidebar.width.value).toBe(ICONS);
    sidebar.width.value = 200;
    expect(sidebar.width.value).toBe(200);
    expect(localStorage.getItem(KEY)).toBeNull();
  });

  it("returns to the default on a double click", () => {
    const sidebar = use();
    sidebar.width.value = 250;
    sidebar.reset();
    expect(sidebar.width.value).toBe(DEFAULT);
  });
});

describe("the keys of the edge", () => {
  it("moves by steps, down to the icons and back", () => {
    const sidebar = use();
    key(sidebar, "ArrowRight");
    expect(sidebar.width.value).toBe(DEFAULT + 16);
    key(sidebar, "End");
    expect(sidebar.width.value).toBe(MAX);
    for (let i = 0; i < 6; i++) key(sidebar, "ArrowLeft");
    expect(sidebar.width.value).toBe(MIN);
    key(sidebar, "ArrowLeft");
    expect(sidebar.width.value).toBe(ICONS);
    key(sidebar, "ArrowRight");
    expect(sidebar.width.value).toBe(MIN);
    key(sidebar, "Home");
    expect(sidebar.width.value).toBe(ICONS);
  });

  it("folds on Enter and comes back to the width it had", () => {
    const sidebar = use();
    sidebar.width.value = 250;
    key(sidebar, "Enter");
    expect(sidebar.width.value).toBe(ICONS);
    key(sidebar, "Enter");
    expect(sidebar.width.value).toBe(250);
  });

  it("leaves the other keys and the shortcuts alone", () => {
    const sidebar = use();
    expect(key(sidebar, "a")).toBe(false);
    expect(key(sidebar, "ArrowLeft", { altKey: true })).toBe(false);
    expect(sidebar.width.value).toBe(DEFAULT);
  });
});
