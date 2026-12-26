// @vitest-environment jsdom
import { screen } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { createApp, h, ref, type App } from "vue";

import SelectBox from "../src/components/SelectBox.vue";
import { axeViolations } from "./axe";

let app: App | undefined;
afterEach(() => {
  app?.unmount();
  document.body.innerHTML = "";
});

const options = [
  { value: "a", label: "Alpha" },
  { value: "b", label: "Bravo", disabled: true },
  { value: "c", label: "Charlie" },
  { value: "d", label: "Delta" },
  { value: "", label: "Aucun" },
];

/** A drop-down in a dialog that Escape would close. */
function mountField() {
  const value = ref("c");
  const changes: string[] = [];
  const escaped: string[] = [];
  document.title = "Essai";
  const root = document.body.appendChild(document.createElement("main"));
  app = createApp(() =>
    h("div", { onKeydown: (e: KeyboardEvent) => e.key === "Escape" && escaped.push(e.key) }, [
      h("label", { for: "f" }, "Lettre"),
      h(SelectBox<string>, {
        id: "f",
        options,
        modelValue: value.value,
        "onUpdate:modelValue": (next: string) => {
          value.value = next;
          changes.push(next);
        },
      }),
      h("button", { type: "button" }, "Après"),
    ]),
  );
  app.mount(root);
  return { value, changes, escaped, field: screen.getByRole("combobox", { name: "Lettre" }) };
}

const active = (field: HTMLElement) =>
  document.getElementById(field.getAttribute("aria-activedescendant")!)!.firstElementChild!.textContent;

describe("the drop-down", () => {
  it.each(["{Enter}", " ", "{F4}", "{Alt>}{ArrowDown}{/Alt}"])("opens on %s, on the chosen option", async (key) => {
    const user = userEvent.setup();
    const { field, changes } = mountField();
    field.focus();
    await user.keyboard(key);
    expect(field.getAttribute("aria-expanded")).toBe("true");
    expect(field.getAttribute("aria-controls")).toBe(screen.getByRole("listbox", { name: "Lettre" }).id);
    expect(active(field)).toBe("Charlie");
    expect(screen.getByRole("option", { name: "Charlie" }).getAttribute("aria-selected")).toBe("true");
    expect(changes).toEqual([]);
  });

  it("moves with the arrows, Home and End, past a disabled option, and Enter chooses", async () => {
    const user = userEvent.setup();
    const { field, changes } = mountField();
    field.focus();
    await user.keyboard("{Enter}{ArrowUp}");
    expect(active(field)).toBe("Alpha");
    await user.keyboard("{ArrowDown}");
    expect(active(field)).toBe("Charlie");
    await user.keyboard("{End}");
    expect(active(field)).toBe("Aucun");
    await user.keyboard("{Home}d");
    expect(active(field)).toBe("Delta");
    expect(changes).toEqual([]);
    expect(await axeViolations()).toEqual([]);
    await user.keyboard("{Enter}");
    expect(changes).toEqual(["d"]);
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(document.activeElement).toBe(field);
  });

  it("changes its value without opening, as a native one does", async () => {
    const user = userEvent.setup();
    const { field, changes } = mountField();
    field.focus();
    await user.keyboard("{ArrowUp}");
    await user.keyboard("{End}");
    await user.keyboard("d");
    expect(changes).toEqual(["a", "", "d"]);
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("closes on Escape without the dialog around knowing, and on Tab", async () => {
    const user = userEvent.setup();
    const { field, changes, escaped } = mountField();
    field.focus();
    await user.keyboard("{Enter}{ArrowDown}{Escape}");
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(escaped).toEqual([]);
    await user.keyboard("{Escape}");
    expect(escaped).toEqual(["Escape"]);
    await user.keyboard("{Enter}");
    await user.tab();
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Après" }));
    expect(changes).toEqual([]);
  });

  it("is chosen with the pointer, and closes on a click outside", async () => {
    const user = userEvent.setup();
    const { field, changes } = mountField();
    await user.click(screen.getByText("Lettre"));
    expect(document.activeElement).toBe(field);
    expect(screen.queryByRole("listbox")).toBeNull();
    await user.click(field);
    await user.click(screen.getByRole("option", { name: "Bravo" }));
    expect(screen.getByRole("listbox")).toBeTruthy();
    await user.click(screen.getByRole("option", { name: "Delta" }));
    expect(changes).toEqual(["d"]);
    await user.click(field);
    await user.click(document.body);
    expect(screen.queryByRole("listbox")).toBeNull();
  });
});
