import { fireEvent, screen } from "@testing-library/dom";
import { readdirSync, readFileSync } from "node:fs";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createApp, h, ref, type App, type Component } from "vue";

import BaseBanner from "../src/components/BaseBanner.vue";
import BaseButton from "../src/components/BaseButton.vue";
import BaseCard from "../src/components/BaseCard.vue";
import KpiTile from "../src/components/KpiTile.vue";
import StatePill from "../src/components/StatePill.vue";
import ToggleSwitch from "../src/components/ToggleSwitch.vue";
import { axeViolations } from "./axe";

let app: App | undefined;
document.title = "Essai";
afterEach(() => {
  app?.unmount();
  document.body.innerHTML = "";
});

function show(component: Component, props: Record<string, unknown>, words?: string): void {
  app = createApp({ render: () => h("main", [h("h1", "Essai"), h(component, props, words ? { default: () => words } : undefined)]) });
  app.mount(document.body.appendChild(document.createElement("div")));
}

describe("BaseButton", () => {
  it("does not send a form unless asked to, and takes its look, its name and its other attributes", async () => {
    show(BaseButton, { look: "primary", large: true, name: "Relire demo-site", class: "own", title: "x" }, "Relire");
    const button = screen.getByRole("button", { name: "Relire demo-site" });
    expect(button.getAttribute("type")).toBe("button");
    expect([...button.classList].sort()).toEqual(["large", "own", "primary"]);
    expect(button.title).toBe("x");
    expect(button.hasAttribute("aria-disabled")).toBe(false);
    expect(await axeViolations()).toEqual([]);
  });

  it("stays reachable when it is not available, and does nothing", () => {
    const click = vi.fn();
    show(BaseButton, { unavailable: true, onClick: click }, "Relire");
    const button = screen.getByRole("button");
    button.focus();
    expect(document.activeElement).toBe(button);
    expect(button.getAttribute("aria-disabled")).toBe("true");
    fireEvent.click(button);
    expect(click).not.toHaveBeenCalled();
  });

  it("says a click once, and can be given the focus", () => {
    const click = vi.fn();
    const button = ref<InstanceType<typeof BaseButton> | null>(null);
    app = createApp({ setup: () => () => h(BaseButton, { ref: button, onClick: click }, () => "Relire") });
    app.mount(document.body.appendChild(document.createElement("div")));
    button.value!.focus();
    expect(document.activeElement).toBe(screen.getByRole("button"));
    fireEvent.click(screen.getByRole("button"));
    expect(click).toHaveBeenCalledTimes(1);
  });
});

describe("ToggleSwitch", () => {
  it.each([true, false])("says whether it is on: %s", async (on) => {
    const click = vi.fn();
    show(ToggleSwitch, { on, name: "Notifications", onClick: click });
    const button = screen.getByRole("switch", { name: "Notifications" });
    expect(button.getAttribute("aria-checked")).toBe(String(on));
    fireEvent.click(button);
    expect(click).toHaveBeenCalledTimes(1);
    expect(await axeViolations()).toEqual([]);
  });

  it("does nothing when it is not available", () => {
    const click = vi.fn();
    show(ToggleSwitch, { on: false, name: "Notifications", unavailable: true, onClick: click });
    fireEvent.click(screen.getByRole("switch"));
    expect(click).not.toHaveBeenCalled();
  });
});

it("StatePill carries the state it is given, and no other", () => {
  show(StatePill, { run: "failed" }, "En échec");
  const pill = screen.getByText("En échec");
  expect({ ...pill.dataset }).toEqual({ run: "failed" });
});

it("BaseCard is a section named by its title, or what the page needs there", () => {
  show(BaseCard, { "aria-label": "Rôles", class: "wide" }, "Sensei");
  expect(screen.getByRole("region", { name: "Rôles" }).className).toBe("card wide");
  app!.unmount();
  show(BaseCard, { as: "div" }, "Sensei");
  expect(screen.getByText("Sensei").tagName).toBe("DIV");
});

it("BaseBanner is an error unless told otherwise, and keeps its role", () => {
  show(BaseBanner, { role: "alert" }, "Injoignable");
  expect(screen.getByRole("alert").dataset.severity).toBe("danger");
  app!.unmount();
  show(BaseBanner, { severity: "info", split: true }, "Prête");
  expect(screen.getByText("Prête").dataset.severity).toBe("info");
  expect(screen.getByText("Prête").className).toBe("banner split");
});

it("KpiTile says its label before its figure, and leads somewhere only with an address", () => {
  show(KpiTile, { label: "Ateliers" }, "sur deux environnements");
  expect(screen.queryByRole("link")).toBeNull();
  expect(screen.getByRole("listitem").textContent).toMatch(/^Ateliers.*sur deux environnements$/);
  app!.unmount();
  show(KpiTile, { label: "Ateliers", href: "#/workspaces" });
  expect(screen.getByRole("link", { name: "Ateliers" }).getAttribute("href")).toBe("#/workspaces");
});

describe("the views use the components, not what they are made of", () => {
  // Where a component of the design system is made.
  const made: [string, RegExp, string[]][] = [
    ["<button>", /<button\b/, ["BaseButton", "SelectBox", "ToggleSwitch"]],
    ["a pill", /class="[^"]*\bbadge\b/, ["StatePill"]],
    ["a card, a tile or a banner", /class="([^"]* )?(card|tile|banner)[ "]/, ["BaseCard", "KpiTile", "BaseBanner"]],
    ["a button of Reka UI without BaseButton", /<(((Alert)?Dialog|Popover)(Trigger|Close|Cancel)|AlertDialogAction)\b(?!( v-else)? as-child)/, []],
  ];
  const views = readdirSync("src", { recursive: true, encoding: "utf8" }).filter((file) => file.endsWith(".vue"));

  it.each(made)("%s", (_what, pattern, allowed) => {
    const found = views.filter((file) => {
      const name = file.replace(/^.*[\\/]/, "").replace(".vue", "");
      const source = readFileSync(`src/${file}`, "utf8");
      return !allowed.includes(name) && pattern.test(source.slice(source.indexOf("<template>")));
    });
    expect(found).toEqual([]);
  });
});
