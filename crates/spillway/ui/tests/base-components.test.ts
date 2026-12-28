import { fireEvent, screen } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { readdirSync, readFileSync } from "node:fs";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createApp, h, ref, type App, type Component } from "vue";

import BaseBanner from "../src/components/BaseBanner.vue";
import BaseButton from "../src/components/BaseButton.vue";
import BaseCard from "../src/components/BaseCard.vue";
import CheckBox from "../src/components/CheckBox.vue";
import ChoiceCard from "../src/components/ChoiceCard.vue";
import ColourSwatches from "../src/components/ColourSwatches.vue";
import DataTable from "../src/components/DataTable.vue";
import EmptyState from "../src/components/EmptyState.vue";
import FilterTabs from "../src/components/FilterTabs.vue";
import FormField from "../src/components/FormField.vue";
import GaugeBar from "../src/components/GaugeBar.vue";
import KpiTile from "../src/components/KpiTile.vue";
import StatePill from "../src/components/StatePill.vue";
import TabGroup from "../src/components/TabGroup.vue";
import TextInput from "../src/components/TextInput.vue";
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

describe("FormField", () => {
  const words = () => document.getElementById(screen.getByRole("textbox").getAttribute("aria-describedby")!.split(" ")[0]!);
  function field(props: Record<string, unknown>, more: Record<string, () => string> = {}): void {
    app = createApp({
      render: () =>
        h("main", [
          h("h1", "Essai"),
          h(FormField, { label: "Nom", ...props } as never, {
            default: (given: object) => h(TextInput, { ...given, modelValue: "demo" }),
            ...more,
          }),
        ]),
    });
    app.mount(document.body.appendChild(document.createElement("div")));
  }

  it("names its control, and links the help to it", async () => {
    field({ hint: "En minuscules" });
    const input = screen.getByRole("textbox", { name: "Nom" });
    expect(input.hasAttribute("aria-invalid")).toBe(false);
    expect(words()!.textContent).toBe("En minuscules");
    expect(await axeViolations()).toEqual([]);
  });

  it("says an error at once, links it first, and gives more about it", async () => {
    field({ hint: "En minuscules", error: "Nom pris", describedby: "other", id: "name" }, { error: () => "Détail" });
    const input = screen.getByRole("textbox", { name: "Nom" });
    expect(input.getAttribute("aria-invalid")).toBe("true");
    expect(input.getAttribute("aria-describedby")).toBe("name-error other name-hint");
    expect(screen.getByRole("alert").id).toBe("name-error");
    expect(screen.getByText(/Détail/)).toBeTruthy();
  });

  it("keeps the room of an error checked while typing, and says it politely", () => {
    field({ live: true });
    expect(screen.getByRole("status").textContent).toBe("");
    app!.unmount();
    field({ live: true, error: "Nom pris" });
    expect(screen.getByRole("status").textContent).toBe("Nom pris");
    expect(screen.queryByRole("alert")).toBeNull();
    expect(words()!.textContent).toBe("Nom pris");
  });

  it("leaves a quiet error to the control that takes the focus", () => {
    field({ quiet: true, error: "Sans réponse" });
    expect(screen.queryByRole("alert")).toBeNull();
    expect(words()!.textContent).toBe("Sans réponse");
  });
});

describe("the controls", () => {
  const typed = ref<unknown>();
  function control(component: Component, props: Record<string, unknown>, words?: string): void {
    app = createApp({
      setup: () => () =>
        h(component, { ...props, modelValue: typed.value, "onUpdate:modelValue": (to: unknown) => (typed.value = to) }, () => words),
    });
    app.mount(document.body.appendChild(document.createElement("div")));
  }

  it("TextInput keeps the space being typed when what it gives is trimmed", () => {
    typed.value = "";
    control(TextInput, { "aria-label": "Nom", modelModifiers: { trim: true } });
    const input = screen.getByRole<HTMLInputElement>("textbox");
    input.focus();
    fireEvent.input(input, { target: { value: "demo " } });
    expect(typed.value).toBe("demo");
    expect(input.value).toBe("demo ");
  });

  it("TextInput gives a number for a number, and takes several lines", () => {
    typed.value = 1;
    control(TextInput, { type: "number", "aria-label": "Limite" });
    fireEvent.input(screen.getByRole("spinbutton"), { target: { value: "4" } });
    expect(typed.value).toBe(4);
    app!.unmount();
    typed.value = "un";
    control(TextInput, { multiline: true, rows: 3, "aria-label": "Idée" });
    expect(screen.getByRole("textbox").tagName).toBe("TEXTAREA");
    fireEvent.input(screen.getByRole("textbox"), { target: { value: "un\ndeux" } });
    expect(typed.value).toBe("un\ndeux");
  });

  it("CheckBox is on or off, or one of a list", () => {
    typed.value = false;
    control(CheckBox, {}, "J’accepte");
    fireEvent.click(screen.getByRole("checkbox", { name: "J’accepte" }));
    expect(typed.value).toBe(true);
    app!.unmount();
    typed.value = ["dev"];
    control(CheckBox, { value: "runner" }, "Runner");
    expect(screen.getByRole<HTMLInputElement>("checkbox").checked).toBe(false);
    fireEvent.click(screen.getByRole("checkbox"));
    expect(typed.value).toEqual(["dev", "runner"]);
  });

  it("ChoiceCard is checked when it is the one chosen", () => {
    typed.value = undefined;
    control(ChoiceCard, { value: "private", name: "visibility" }, "Privé");
    const radio = screen.getByRole<HTMLInputElement>("radio", { name: "Privé" });
    expect(radio.checked).toBe(false);
    fireEvent.click(radio);
    expect(typed.value).toBe("private");
  });

  it("ColourSwatches names each colour, and gives the one chosen", () => {
    typed.value = "pink";
    const options = [
      { value: "pink", label: "Rose" },
      { value: "cyan", label: "Cyan" },
    ];
    control(ColourSwatches, { options, "aria-label": "Couleur" });
    expect(screen.getByRole("radiogroup", { name: "Couleur" })).toBeTruthy();
    expect(screen.getByRole<HTMLInputElement>("radio", { name: "Rose" }).checked).toBe(true);
    const cyan = screen.getByRole<HTMLInputElement>("radio", { name: "Cyan" });
    expect(cyan.closest("label")!.dataset.accent).toBe("cyan");
    fireEvent.click(cyan);
    expect(typed.value).toBe("cyan");
  });
});

describe("DataTable", () => {
  const rows = () => h("tr", [h("th", { scope: "row" }, "demo-site"), h("td", "Ouvrir")]);
  function table(props: Record<string, unknown>): void {
    app = createApp({
      render: () => h("main", [h("h1", "Essai"), h(DataTable, { caption: "Projets", columns: ["Projet", { name: "Actions", hidden: true }], ...props }, rows)]),
    });
    app.mount(document.body.appendChild(document.createElement("div")));
  }

  it("names its table and its columns, even hidden, and is reached with the keyboard", async () => {
    table({});
    expect(screen.getByRole("table", { name: "Projets" })).toBeTruthy();
    expect(screen.getAllByRole("columnheader").map((one) => one.textContent)).toEqual(["Projet", "Actions"]);
    expect(screen.getByRole("region", { name: "Projets" }).tabIndex).toBe(0);
    expect(await axeViolations()).toEqual([]);
  });

  it("adds no region and no stop of the keyboard without its frame", () => {
    table({ bare: true });
    expect(screen.queryByRole("region")).toBeNull();
    expect(document.querySelector("[tabindex]")).toBeNull();
  });
});

it("TabGroup shows the view of its tab, and the arrows change it", async () => {
  const shown = ref("logs");
  const tabs = [
    { value: "information", label: "Informations", count: 3 },
    { value: "logs", label: "Journaux", count: "(2)" },
  ];
  app = createApp({
    setup: () => () =>
      h(
        TabGroup as Component,
        { label: "Atelier", tabs, modelValue: shown.value, "onUpdate:modelValue": (to: string) => (shown.value = to) },
        { information: () => "Le projet", logs: () => "Les lignes" },
      ),
  });
  app.mount(document.body.appendChild(document.createElement("div")));
  expect(screen.getByRole("tabpanel").textContent).toBe("Les lignes");
  // A count that the view says itself is not read with the tab.
  expect(screen.getByRole("tab", { name: "Informations" })).toBeTruthy();
  screen.getByRole("tab", { name: "Journaux (2)" }).focus();
  await userEvent.keyboard("{ArrowLeft}");
  await expect.poll(() => shown.value).toBe("information");
  await expect.poll(() => screen.getByRole("tabpanel").textContent).toBe("Le projet");
});

it("FilterTabs says which choice is the one in place", () => {
  const change = vi.fn();
  show(FilterTabs as Component, {
    label: "Affichées",
    options: [
      { value: "unread", label: "Non lues" },
      { value: "all", label: "Toutes" },
    ],
    modelValue: "unread",
    "onUpdate:modelValue": change,
  });
  expect(screen.getByRole("button", { pressed: true }).textContent).toBe("Non lues");
  fireEvent.click(screen.getByRole("button", { name: "Toutes" }));
  expect(change).toHaveBeenCalledWith("all");
});

it.each([
  [1, 4, "25", "false"],
  [5, 4, "100", "true"],
  [0, 0, "0", "true"],
])("GaugeBar draws %i of %i, never past its end", (used, limit, width, full) => {
  show(GaugeBar, { used, limit, description: "Ateliers" });
  const bar = screen.getByRole("img", { name: "Ateliers" });
  expect(bar.dataset.full).toBe(full);
  expect(bar.querySelector(".gauge-fill")!.getAttribute("width")).toBe(width);
});

it("EmptyState says what is missing at the level of the page, and draws actions only when given", async () => {
  show(EmptyState, { title: "Aucun projet", level: 2 }, "Créez un dépôt.");
  expect(screen.getByRole("heading", { level: 2, name: "Aucun projet" })).toBeTruthy();
  expect(document.querySelector(".actions")).toBeNull();
  expect(await axeViolations()).toEqual([]);
});

describe("the views use the components, not what they are made of", () => {
  // Where a component of the design system is made.
  const made: [string, RegExp, string[]][] = [
    ["<button>", /<button\b/, ["BaseButton", "SelectBox", "ToggleSwitch"]],
    ["a pill", /class="[^"]*\bbadge\b/, ["StatePill"]],
    ["a card, a tile or a banner", /class="([^"]* )?(card|tile|banner)[ "]/, ["BaseCard", "KpiTile", "BaseBanner"]],
    // The rows of its table are the choices: neither a label beside them nor a frame.
    ["a field", /<(label|input|textarea)\b/, ["FormField", "TextInput", "CheckBox", "ChoiceCard", "ColourSwatches", "GithubRepositoryPicker"]],
    ["a table", /<table\b/, ["DataTable"]],
    ["tabs", /<Tabs|class="([^"]* )?tabs[ "]/, ["TabGroup", "FilterTabs"]],
    ["a gauge", /class="([^"]* )?gauge[ "]/, ["GaugeBar"]],
    ["an empty state", /class="([^"]* )?empty[ "]/, ["EmptyState"]],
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
