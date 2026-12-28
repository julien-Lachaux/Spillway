import { within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { readdirSync, readFileSync } from "node:fs";
import { afterEach, describe, expect, it } from "vitest";

import { fakeClient } from "../src/data/client";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

describe("keyboard", () => {
  it("starts with the skip link, then the bar of the menu, the search and the sections", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient());
    await screen.findByRole("link", { name: "dev-server-1" });
    await user.tab();
    expect(document.activeElement?.textContent).toBe("Aller au contenu");
    // Not available, back and forward keep their place.
    for (const name of ["Masquer le menu", "Retour à l'écran précédent", "Écran suivant", "Actualiser", /^Chercher ou agir/]) {
      await user.tab();
      expect(document.activeElement).toBe(screen.getByRole("button", { name }));
    }
    for (const section of screen.getAllByRole("link", { name: /^(Aperçu|Environnements|Groupes|Projets|Ateliers|Runners|Orchestrateur|Notifications.*|Journal|Règles|Configuration)$/ })) {
      await user.tab();
      expect(document.activeElement).toBe(section);
    }
  });

  it.each(["#/overview", "#/environments", "#/environments/local", "#/projects", "#/projects/demo-api", "#/workspaces", "#/workspaces/local%2Fdemo-site-fix-login", "#/runners", "#/orchestrator", "#/tasks", "#/tasks/local%2Ft-1", "#/activity", "#/journal", "#/rules", "#/configuration", "#/groups", "#/groups/tools", "#/groups/site", "#/notifications", "#/welcome", "#/link-github"])(
    "reaches every control of %s, in the order of the page",
    async (hash) => {
      const user = userEvent.setup();
      const screen = mount(fakeClient(), hash);
      await screen.findByRole("heading", { level: 1 });
      await expect.poll(() => document.querySelector("main a[href], main input, main button.primary")).toBeTruthy();
      // A tab list is one stop, on its selected tab: the arrows move inside it. jsdom also goes into
      // a closed row menu, which a browser skips: e2e/keyboard.spec.ts checks that.
      const controls = [...document.querySelectorAll<HTMLElement>("a[href], button, summary, select, input, textarea, [tabindex='0']")]
        .filter((c) => c.getAttribute("role") !== "tab" && !c.closest("[hidden]"))
        .map((c) =>
          c.getAttribute("role") === "tablist" ? c.querySelector<HTMLElement>("[aria-selected='true']")! : c,
        );
      for (const control of controls) {
        await user.tab();
        expect(document.activeElement).toBe(control);
      }
    },
  );
});

describe("a creation form", () => {
  it.each(["#/tasks/new", "#/workspaces/new", "#/add-environment", "#/new-project", "#/new-group", "#/groups/tools/edit"])(
    "keeps the focus inside the dialog of %s, on each of its controls",
    async (hash) => {
      const user = userEvent.setup();
      const screen = mount(fakeClient(), hash);
      await screen.findByRole("heading", { level: 1 }).catch(() => null);
      const dialog = await within(document.body).findByRole("dialog");
      // Read again each time: a card may come in while the focus moves.
      const controls = () => [...dialog.querySelectorAll<HTMLElement>("a[href], button, select, input:not([disabled]), textarea")];
      await expect.poll(() => dialog.contains(document.activeElement)).toBe(true);
      const reached = new Set<Element>([document.activeElement!]);
      for (let stop = 0; stop < controls().length; stop++) {
        await user.tab();
        expect(dialog.contains(document.activeElement)).toBe(true);
        reached.add(document.activeElement!);
      }
      for (const control of controls()) expect(reached).toContain(control);
    },
  );
});

describe("structure", () => {
  // Contrast needs a rendering engine: contrast.test.ts checks the colour tokens instead.
  it("writes no state as a cross or a triangle: both are drawn (StateSign.vue)", () => {
    const files = readdirSync("src", { recursive: true, encoding: "utf8" }).filter((name) => /\.(vue|ts|css)$/.test(name));
    expect(files.length).toBeGreaterThan(50);
    expect(files.filter((name) => /[✕✖✗×▲△⚠]/.test(readFileSync(`src/${name}`, "utf8")))).toEqual([]);
  });

  it("removes the focus outline nowhere", () => {
    const css = readFileSync("src/theme.css", "utf8");
    expect(css).toContain(":focus-visible");
    expect(css).not.toMatch(/outline:\s*(none|0)\b/);
  });

  // A rule left open swallows all that follow it, and neither the build nor the browser says so.
  it("closes every rule of the style sheet", () => {
    const css = readFileSync("src/theme.css", "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
    expect(css.split("{").length).toBe(css.split("}").length);
  });
});
