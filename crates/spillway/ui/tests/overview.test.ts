import userEvent from "@testing-library/user-event";
import { within } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";

import { fakeClient } from "../src/data/client";
import fake from "../src/data/fake.json";
import type { EnvironmentSnapshot } from "../src/data/types";
import { attention } from "../src/model";
import { parse } from "../src/route";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

const environments = fake.environments as unknown as EnvironmentSnapshot[];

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
    expect(tiles.textContent).toContain(String(attention(environments).length));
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

  it("lists what waits for the operator, critical first", () => {
    const issues = attention(environments);
    const titles = issues.map((i) => i.title);
    expect(titles).toContain("Environnement dev-server-2 injoignable");
    expect(titles).toContain("Version incompatible sur dev-server-3");
    expect(titles).toContain("Atelier en échec : demo-site-feat-export");
    expect(titles).toContain("Mémoire de dev-server-1 au-dessus du seuil");
    expect(titles).toContain("Vérification en échec sur dev-server-1");
    const first = issues.findIndex((i) => i.severity === "warning");
    expect(issues.slice(first).every((i) => i.severity === "warning")).toBe(true);
    expect(attention([])).toEqual([]);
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
