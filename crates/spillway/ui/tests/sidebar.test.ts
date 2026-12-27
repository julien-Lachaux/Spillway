import { effectScope } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { DEFAULT, DWELL_MS, fit, ICONS, LEAVE_MS, MAX, MIN, useSidebar } from "../src/sidebar";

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

describe("a hidden sidebar", () => {
  const pointer = (more: Partial<PointerEvent> = {}) => ({ pointerType: "mouse", buttons: 0, ...more }) as PointerEvent;
  const hidden = () => {
    const sidebar = use();
    sidebar.toggle();
    return sidebar;
  };
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("stays hidden when the application starts again, and comes back with the same switch", () => {
    hidden();
    expect(localStorage.getItem("spillway.sidebar.hidden")).toBe("true");
    const again = use();
    expect(again.hidden.value).toBe(true);
    again.toggle();
    expect(use().hidden.value).toBe(false);
  });

  it("comes once the pointer has rested on the edge, not when it only crosses it", () => {
    const sidebar = hidden();
    sidebar.enterEdge(pointer());
    vi.advanceTimersByTime(DWELL_MS - 1);
    sidebar.leaveEdge(pointer());
    vi.advanceTimersByTime(1000);
    expect(sidebar.peeking.value).toBe(false);
    sidebar.enterEdge(pointer());
    vi.advanceTimersByTime(DWELL_MS);
    expect(sidebar.peeking.value).toBe(true);
  });

  it.each([pointer({ pointerType: "touch" }), pointer({ buttons: 1 })])("ignores a finger and a held button", (event) => {
    const sidebar = hidden();
    sidebar.enterEdge(event);
    vi.advanceTimersByTime(1000);
    expect(sidebar.peeking.value).toBe(false);
  });

  it("goes a moment after the pointer left it, unless it came back or drags the edge", () => {
    const sidebar = hidden();
    sidebar.enterEdge(pointer());
    vi.advanceTimersByTime(DWELL_MS);
    sidebar.leave();
    vi.advanceTimersByTime(LEAVE_MS - 1);
    sidebar.enter();
    vi.advanceTimersByTime(1000);
    expect(sidebar.peeking.value).toBe(true);
    sidebar.dragging.value = true;
    sidebar.leave();
    vi.advanceTimersByTime(1000);
    expect(sidebar.peeking.value).toBe(true);
    sidebar.dragging.value = false;
    sidebar.leave();
    vi.advanceTimersByTime(LEAVE_MS);
    expect(sidebar.peeking.value).toBe(false);
  });

  it("goes when the pointer leaves the edge for elsewhere than the sidebar still sliding in", () => {
    const sidebar = hidden();
    const inside = document.createElement("div");
    inside.id = "sidebar";
    for (const [into, stays] of [[inside, true], [null, false]] as const) {
      sidebar.enterEdge(pointer());
      vi.advanceTimersByTime(DWELL_MS);
      sidebar.leaveEdge(pointer({ relatedTarget: into }));
      vi.advanceTimersByTime(LEAVE_MS);
      expect(sidebar.peeking.value).toBe(stays);
      sidebar.escape();
    }
  });

  it("goes at once on Escape, which is otherwise left to the screen", () => {
    const sidebar = hidden();
    expect(sidebar.escape()).toBe(false);
    sidebar.enterEdge(pointer());
    vi.advanceTimersByTime(DWELL_MS);
    expect(sidebar.escape()).toBe(true);
    expect(sidebar.peeking.value).toBe(false);
    expect(sidebar.hidden.value).toBe(true);
  });
});
