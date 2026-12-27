import userEvent from "@testing-library/user-event";
import { within } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";

import { fakeClient } from "../src/data/client";
import derived from "../src/data/derived.json";
import type { Issue } from "../src/data/types";
import { describe as words } from "../src/model";
import { parse } from "../src/route";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

const issues = derived.attention as unknown as Issue[];

async function card(name: string) {
  const screen = mount(fakeClient(), "#/overview");
  const link = await screen.findByRole("link", { name });
  return link.closest("li") as HTMLElement;
}

describe("the overview screen", () => {
  it("is the first screen, and the current section", async () => {
    const screen = mount(fakeClient(), "");
    expect(await screen.findByRole("heading", { level: 1, name: "Aperçu" })).toBeTruthy();
    expect(screen.getByRole("link", { name: "Aperçu" }).getAttribute("aria-current")).toBe("page");
    expect(document.title).toBe("Aperçu · Spillway");
  });

  it("counts what waits, the workspaces and the runs", async () => {
    const screen = mount(fakeClient(), "#/overview");
    const tiles = await screen.findByRole("list", { name: "Indicateurs" });
    await screen.findByText("1 en cours · 1 en attente");
    expect(tiles.textContent).toContain("6 / 12");
    expect(tiles.textContent).toContain(String(issues.length));
    expect(tiles.textContent).toContain("Tâches");
    expect(within(tiles).getByRole("img", { name: "6 ateliers sur 12" })).toBeTruthy();
  });

  it("shows load and measures of a reachable environment, with its alert", async () => {
    const one = await card("dev-server-1");
    expect(within(one).getByRole("img", { name: "3 ateliers sur 4" })).toBeTruthy();
    expect(await within(one).findByRole("img", { name: "1 runs en cours sur 1" })).toBeTruthy();
    const curve = await within(one).findByRole("img", { name: /^Mémoire de dev-server-1/ });
    // The missing minute stays a gap: two lines, not one.
    expect(curve.querySelectorAll("polyline")).toHaveLength(2);
    expect(one.textContent).toContain("seuil 85 %");
  });

  it("shows no current measure for an unreachable environment", async () => {
    const stale = await card("dev-server-2");
    expect(stale.textContent).toContain("Mesures indisponibles");
    expect(stale.textContent).toContain("Dernier contact");
    expect(within(stale).queryByRole("img", { name: /CPU/ })).toBeNull();
  });

  it("words what the core says waits, in its order", async () => {
    const titles = issues.map((i) => words(i).title);
    expect(titles).toContain("Environnement dev-server-2 injoignable");
    expect(titles).toContain("Version incompatible sur dev-server-3");
    expect(titles).toContain("Atelier en échec : demo-site-feat-export");
    expect(titles).toContain("Mémoire de dev-server-1 au-dessus du seuil");
    expect(titles).toContain("Vérification en échec sur dev-server-1");
    const screen = mount(fakeClient(), "#/overview");
    const section = await screen.findByRole("region", { name: /^À traiter/ });
    const shown = [...section.querySelectorAll("strong")].map((s) => s.textContent);
    expect(shown).toEqual(titles);
  });

  it("says what each issue asks for in words too, and counts the red ones as critical", async () => {
    const screen = mount(fakeClient(), "#/overview");
    const section = await screen.findByRole("region", { name: /^À traiter/ });
    const said = (title: RegExp) => {
      const row = within(section).getByText(title).closest("li")!;
      return [row.querySelector(".rail")!.getAttribute("data-tone"), row.querySelector(".visually-hidden")!.textContent];
    };
    expect(said(/^Version incompatible/)).toEqual(["failure", "Critique : "]);
    expect(said(/^Vérification en échec/)).toEqual(["failure", "Critique : "]);
    expect(said(/^Mémoire de dev-server-1/)).toEqual(["grant", "Attention : "]);
    expect(said(/Rotate the tokens/)).toEqual(["review", "Relecture : "]);
    const commands = [...section.querySelectorAll('.rail[data-tone="command"] + div .visually-hidden')];
    expect(commands.map((e) => e.textContent)).toEqual(["Commandes à approuver : ", "Commandes à approuver : "]);
    const red = section.querySelectorAll('.rail[data-tone="failure"]').length;
    expect(red).toBeGreaterThan(1);
    expect(screen.getByText(`${red} critiques`)).toBeTruthy();
  });

  it("gives each issue one button, named after where it leads", async () => {
    const screen = mount(fakeClient(), "#/overview");
    const section = await screen.findByRole("region", { name: /^À traiter/ });
    expect(within(section).queryByRole("button")).toBeNull();
    const to = (name: string) => within(section).getByRole("link", { name }).getAttribute("href");
    expect(to("Voir les versions : Version incompatible sur dev-server-3")).toBe("#/configuration/versions");
    expect(to("Voir l'atelier : Atelier en échec : demo-site-feat-export")).toMatch(/^#\/workspaces\/.+demo-site-feat-export$/);
    expect(within(section).getAllByRole("listitem")).toHaveLength(issues.length);
  });

  it("leads to a section with the keyboard, and moves the focus to its title", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/overview");
    const link = await screen.findByRole("link", { name: "Environnements" });
    link.focus();
    await user.keyboard("{Enter}");
    const title = await screen.findByRole("heading", { level: 1, name: "Environnements" });
    await expect.poll(() => document.activeElement).toBe(title);
  });

  it("takes an unknown address to the overview", () => {
    expect(parse("#/nowhere").screen).toBe("overview");
    expect(parse("#/environments/%E0%A4%A").item).toBeNull();
  });

  it("has no violation that axe can see without a browser", async () => {
    const screen = mount(fakeClient(), "#/overview");
    await screen.findByText("1 en cours · 1 en attente");
    expect(await axeViolations()).toEqual([]);
  });
});
