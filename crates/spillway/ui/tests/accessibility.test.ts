import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { readFileSync } from "node:fs";
import { afterEach, describe, expect, it } from "vitest";

import { fakeClient } from "../src/data/client";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

describe("keyboard", () => {
  it("starts with the skip link, then reaches the first environment", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient());
    const first = await screen.findByRole("button", { name: "local" });
    await user.tab();
    expect(document.activeElement?.textContent).toBe("Aller au contenu");
    await user.tab();
    expect(document.activeElement).toBe(first);
  });

  it.each(["{Enter}", " "])("folds and unfolds an environment with %j", async (key) => {
    const user = userEvent.setup();
    const screen = mount(fakeClient());
    const trigger = await screen.findByRole("button", { name: "local" });
    trigger.focus();
    await user.keyboard(key);
    expect(trigger.getAttribute("aria-expanded")).toBe("false");
    expect(screen.queryByText("demo-site-fix-login")).toBeNull();
    await user.keyboard(key);
    expect(trigger.getAttribute("aria-expanded")).toBe("true");
    expect(screen.getByText("demo-site-fix-login")).toBeTruthy();
  });

  it("reaches every control, in the order of the page", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient());
    await screen.findByRole("button", { name: "local" });
    const controls = [...document.querySelectorAll<HTMLElement>('a[href], button, [tabindex="0"]')];
    for (const control of controls) {
      await user.tab();
      expect(document.activeElement).toBe(control);
    }
  });
});

describe("structure", () => {
  // Contrast needs a rendering engine: contrast.test.ts checks the colour tokens instead.
  it("has no violation that axe can see without a browser", async () => {
    document.documentElement.lang = "fr";
    document.title = "Spillway";
    const screen = mount(fakeClient());
    await screen.findByRole("button", { name: "local" });
    const result = await axe.run(document, { rules: { "color-contrast": { enabled: false } } });
    expect(result.violations.map((v) => `${v.id}: ${v.help}`)).toEqual([]);
  });

  it("removes the focus outline nowhere", () => {
    const css = readFileSync("src/theme.css", "utf8");
    expect(css).toContain(":focus-visible");
    expect(css).not.toMatch(/outline:\s*(none|0)\b/);
  });
});
