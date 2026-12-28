import { screen as page, waitFor } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createApp, h } from "vue";

import { fakeClient } from "../src/data/client";
import { fakeWindow } from "../src/data/window";
import { accents, draw, keptAccent, keptZoom, SAID_MS, stepped, useDisplay, zooms, type Display, type Zoom } from "../src/display";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

const KEY = "spillway.display.zoom";
const COLOUR = "spillway.display.accent";
const leaving: (() => void)[] = [];

/** The zoom alone, over a window that notes what it is asked. */
function use() {
  const frame = { ...fakeWindow(), setZoom: vi.fn(async () => {}) };
  let display!: Display;
  const app = createApp({
    setup() {
      display = useDisplay(frame);
      return () => h("div");
    },
  });
  app.mount(document.createElement("div"));
  leaving.push(() => app.unmount());
  return { ...display, frame };
}

let now = 0;
/** Turns the wheel, `after` milliseconds after the last time. */
function wheel(deltaY: number, more: WheelEventInit = {}, after = 1000): boolean {
  const event = new WheelEvent("wheel", { deltaY, ctrlKey: true, cancelable: true, bubbles: true, ...more });
  Object.defineProperty(event, "timeStamp", { value: (now += after) });
  document.body.dispatchEvent(event);
  return event.defaultPrevented;
}
function press(key: string, more: KeyboardEventInit = {}): boolean {
  const event = new KeyboardEvent("keydown", { key, ctrlKey: true, cancelable: true, bubbles: true, ...more });
  document.body.dispatchEvent(event);
  return event.defaultPrevented;
}

beforeEach(() => localStorage.clear());
afterEach(() => {
  leaving.splice(0).forEach((leave) => leave());
  unmountAll();
  vi.restoreAllMocks();
  vi.useRealTimers();
  localStorage.clear();
});

describe("the zoom kept", () => {
  it("is 100 % the first time, then what was left", () => {
    expect(keptZoom()).toBe(100);
    use().setZoom(125);
    expect(localStorage.getItem(KEY)).toBe("125");
    expect(use().zoom.value).toBe(125);
  });

  it.each(["", "300", "105", "1e2", "<b>", "-100"])("is 100 %% when %j was kept", (value) => {
    localStorage.setItem(KEY, value);
    expect(keptZoom()).toBe(100);
  });

  it("still changes when nothing can be read or kept", () => {
    const refused = () => {
      throw new DOMException("refused", "SecurityError");
    };
    vi.spyOn(Storage.prototype, "getItem").mockImplementation(refused);
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(refused);
    const display = use();
    display.setZoom(150);
    expect(display.zoom.value).toBe(150);
  });
});

describe("the main colour", () => {
  const painted = () => document.documentElement.dataset.accent;

  it("is pink the first time, then the one that was chosen, on the root at once", () => {
    const { accent, setAccent } = use();
    expect([accent.value, painted()]).toEqual(["pink", "pink"]);
    setAccent("cyan");
    expect([accent.value, painted(), localStorage.getItem(COLOUR)]).toEqual(["cyan", "cyan", "cyan"]);
    delete document.documentElement.dataset.accent;
    expect(use().accent.value).toBe("cyan");
    expect(painted()).toBe("cyan");
  });

  it.each(["", "red", "Cyan", "toString", '"><b>'])("is pink when %j was kept", (value) => {
    localStorage.setItem(COLOUR, value);
    expect(keptAccent()).toBe("pink");
  });

  it("still changes when nothing can be kept", () => {
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new DOMException("refused", "QuotaExceededError");
    });
    use().setAccent("green");
    expect(painted()).toBe("green");
  });
});

describe("the scale", () => {
  it("goes from one step to the next, and stops at both ends", () => {
    const seen: Zoom[] = [80];
    while (seen.length < zooms.length) seen.push(stepped(seen.at(-1)!, 1));
    expect(seen).toEqual([...zooms]);
    expect(stepped(200, 1)).toBe(200);
    expect(stepped(80, -1)).toBe(80);
  });
});

describe("the window", () => {
  it("is asked for the new zoom as a factor, and only when it changes", () => {
    const { frame, setZoom } = use();
    setZoom(100);
    expect(frame.setZoom).not.toHaveBeenCalled();
    setZoom(110);
    expect(frame.setZoom.mock.calls).toEqual([[1.1]]);
  });

  it("may refuse: nothing else stops", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    await draw({ ...fakeWindow(), setZoom: () => Promise.reject(new Error("no")) }, 110);
    expect(warn).toHaveBeenCalledOnce();
  });
});

describe("Ctrl and the wheel", () => {
  it("zooms in forward and out backward, one step a notch", () => {
    const { zoom } = use();
    expect(wheel(-100)).toBe(true);
    expect(zoom.value).toBe(110);
    wheel(120);
    wheel(120);
    expect(zoom.value).toBe(90);
  });

  it("counts a wheel that scrolls by lines", () => {
    const { zoom } = use();
    wheel(-3, { deltaMode: WheelEvent.DOM_DELTA_LINE });
    expect(zoom.value).toBe(110);
  });

  it("adds up the crumbs of a touchpad, and forgets them when it turns back", () => {
    const { zoom } = use();
    wheel(-30, {}, 16);
    expect(zoom.value).toBe(100);
    wheel(30, {}, 16);
    wheel(-30, {}, 16);
    expect(zoom.value).toBe(100);
    wheel(-30, {}, 16);
    expect(zoom.value).toBe(110);
  });

  it("does not cross the scale at once", () => {
    const { zoom } = use();
    for (let i = 0; i < 5; i++) wheel(-100, {}, 10);
    expect(zoom.value).toBe(110);
  });

  it("leaves the wheel alone without Ctrl", () => {
    const { zoom } = use();
    expect(wheel(-100, { ctrlKey: false })).toBe(false);
    expect(zoom.value).toBe(100);
  });
});

describe("the keys", () => {
  it.each([
    ["+", {}, 110],
    ["=", {}, 110],
    ["+", { shiftKey: true }, 110],
    ["-", {}, 90],
  ] as const)("Ctrl %s %j", (key, more, to) => {
    const { zoom } = use();
    expect(press(key, more)).toBe(true);
    expect(zoom.value).toBe(to);
  });

  it.each([
    ["0", {}],
    ["à", { code: "Digit0" }],
  ])("Ctrl %s goes back to 100 %%", (key, more) => {
    const display = use();
    display.setZoom(150);
    press(key, more);
    expect(display.zoom.value).toBe(100);
  });

  it("leaves the others, and those with Alt, to what they do", () => {
    const { zoom } = use();
    expect(press("+", { ctrlKey: false })).toBe(false);
    expect(press("+", { altKey: true })).toBe(false);
    expect(press("k")).toBe(false);
    expect(zoom.value).toBe(100);
  });

  it("does nothing once the view is gone", () => {
    const { zoom } = use();
    leaving.splice(0).forEach((leave) => leave());
    expect(press("+")).toBe(false);
    expect(zoom.value).toBe(100);
  });
});

it("says the new zoom for a moment, at the end of the scale too, but not from the settings", () => {
  vi.useFakeTimers();
  const { said, setZoom } = use();
  setZoom(200);
  expect(said.value).toBe(false);
  press("+");
  expect(said.value).toBe(true);
  vi.advanceTimersByTime(SAID_MS - 1);
  press("+");
  vi.advanceTimersByTime(SAID_MS - 1);
  expect(said.value).toBe(true);
  vi.advanceTimersByTime(1);
  expect(said.value).toBe(false);
});

describe("Configuration, Affichage", () => {
  it("zooms by its buttons, which stay reachable at the end of the scale", async () => {
    const user = userEvent.setup();
    localStorage.setItem(KEY, "175");
    const screen = mount(fakeClient(), "#/configuration/display");
    const more = await screen.findByRole("button", { name: "Agrandir l'affichage" });
    await user.click(more);
    expect(screen.getByRole("group", { name: "Zoom" }).textContent).toContain("200");
    expect(more.getAttribute("aria-disabled")).toBe("true");
    expect(document.activeElement).toBe(more);
    expect(await axeViolations()).toEqual([]);
    await user.click(screen.getByRole("button", { name: /Revenir à 100/ }));
    expect(localStorage.getItem(KEY)).toBe("100");
  });

  it("follows the keys, which work from a field and in a dialog too", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/tasks/new");
    await page.findByRole("dialog");
    await user.keyboard("{Control>}+{/Control}");
    await waitFor(() => expect(document.querySelector(".zoom-note")!.textContent).toMatch(/Zoom 110/));
    // Still said: the dialog hides the rest of the page from a screen reader.
    expect(document.querySelector("#content")!.closest("[aria-hidden=true]")).not.toBeNull();
    expect(document.querySelector(".zoom-note")!.closest("[aria-hidden=true]")).toBeNull();
    location.hash = "#/configuration/display";
    expect((await screen.findByRole("group", { name: "Zoom" })).textContent).toContain("110");
  });

  it("changes the main colour, and says which state gives way to it", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/configuration/display");
    const colours = await screen.findByRole("radiogroup", { name: "Couleur principale" });
    expect(colours.querySelectorAll("input")).toHaveLength(accents.length);
    expect(screen.getByRole<HTMLInputElement>("radio", { name: "Rose" }).checked).toBe(true);
    expect(screen.getByText(/ne changent pas/)).toBeTruthy();
    await user.click(screen.getByRole("radio", { name: "Jaune" }));
    expect(document.documentElement.dataset.accent).toBe("yellow");
    expect(localStorage.getItem(COLOUR)).toBe("yellow");
    expect(screen.getByText(/l'avertissement passe à l'orange/).id).toBe(colours.getAttribute("aria-describedby"));
    expect(await axeViolations()).toEqual([]);
  });
});
