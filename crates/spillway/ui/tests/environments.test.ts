import userEvent from "@testing-library/user-event";
import { within } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";

import { fakeClient } from "../src/data/client";
import fake from "../src/data/fake.json";
import type { EnvironmentSnapshot } from "../src/data/types";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

async function row(name: string) {
  const screen = mount(fakeClient());
  const header = await screen.findByRole("rowheader", { name: new RegExp(`^${name}`) });
  return header.closest("tr") as HTMLElement;
}

describe("the environments screen", () => {
  it("lists every environment, linking those that have a name", async () => {
    const screen = mount(fakeClient());
    expect(await screen.findAllByRole("rowheader")).toHaveLength(fake.environments.length);
    expect(screen.getByRole("link", { name: "dev-server-1" }).getAttribute("href")).toBe(
      "#/environments/dev-server-1",
    );
    expect(screen.queryByRole("link", { name: /dev-server-5/ })).toBeNull();
  });

  it.each([
    ["local", "Joignable", "2 / 4"],
    ["dev-server-2", "Injoignable", "1 / 4"],
    ["dev-server-3", "Incompatible", "Incompatible (contrat)"],
    ["dev-server-4", "Injoignable", "Inconnu"],
    ["agent@dev-server-5", "Non confirmé", "Ajouter un environnement"],
  ])("shows the state of %s", async (name, status, detail) => {
    const found = await row(name);
    expect(found.textContent).toContain(status);
    expect(found.textContent).toContain(detail);
  });
});

it("says above the list why an environment does not answer or cannot be acted on", async () => {
  const screen = mount(fakeClient());
  expect(await screen.findByText(/connection timed out/)).toBeTruthy();
  expect(screen.getByText(/update the spillway client/)).toBeTruthy();
});

async function detail(name: string) {
  const screen = mount(fakeClient(), `#/environments/${name}`);
  await screen.findByRole("heading", { level: 1, name });
  return screen;
}
const card = (screen: Awaited<ReturnType<typeof detail>>, name: string) =>
  screen.getByRole("region", { name });

describe("the environment screen", () => {
  it("shows what the environment reports", async () => {
    const screen = await detail("dev-server-1");
    expect(card(screen, "Rôles").textContent).toContain("Runner");
    expect(card(screen, "spillway-env").textContent).toContain("Correctifs");
    expect(card(screen, "Vérifications").textContent).toContain("Identité Git");
    expect(card(screen, "Connexion").textContent).toContain("podman");
    expect(await within(card(screen, "Charge")).findByRole("img", { name: "1 runs en cours sur 1" })).toBeTruthy();
  });

  it("shows the workspaces, repositories and runs in tabs, by keyboard", async () => {
    const user = userEvent.setup();
    const screen = await detail("dev-server-1");
    const tab = screen.getByRole("tab", { name: "Ateliers" });
    expect(screen.getByRole("tabpanel").textContent).toContain("demo-site-feat-search");
    expect(screen.getByRole("tabpanel").textContent).toContain("Une commande du projet a échoué");
    expect(document.body.textContent).not.toContain("ended with status");
    tab.focus();
    await user.keyboard("{ArrowRight}");
    expect(screen.getByRole("tab", { name: "Répertoires" }).getAttribute("aria-selected")).toBe("true");
    expect(screen.getByRole("tabpanel").textContent).toContain("github/acme/demo-api");
    await user.keyboard("{ArrowRight}");
    await expect.poll(() => screen.getByRole("tabpanel").textContent).toContain("run-1");
    expect(screen.getByRole("tabpanel").textContent).toContain("code 1");
  });

  it("keeps the last known data of an unreachable environment, marked as old", async () => {
    const screen = await detail("dev-server-2");
    expect(screen.getByText(/connection timed out/)).toBeTruthy();
    expect(screen.getByText(/Dernières données connues/)).toBeTruthy();
    expect(card(screen, "Ressources").textContent).toContain("Mesures indisponibles");
    expect(screen.getByRole("tabpanel").textContent).toContain("demo-api-feat-tokens");
  });

  it("does not take never read for empty", async () => {
    const screen = await detail("dev-server-4");
    expect(screen.getByRole("tabpanel").textContent).toContain("Ateliers inconnus");
    expect(card(screen, "Vérifications").textContent).toContain("Jamais vérifié");
  });

  it("says that a runner does not answer", async () => {
    const [, one] = fake.environments as unknown as EnvironmentSnapshot[];
    const client = fakeClient();
    const screen = mount(
      { ...client, listRuns: () => Promise.reject(new Error("no")) },
      `#/environments/${one!.name}`,
    );
    const user = userEvent.setup();
    await user.click(await screen.findByRole("tab", { name: "File" }));
    expect(await screen.findByText(/le runner ne répond pas/)).toBeTruthy();
  });

  it("shows the last known runs of a silent runner, dated and not counted as running", async () => {
    const [, one] = fake.environments as unknown as EnvironmentSnapshot[];
    const environments = [{ ...one!, status: "stale" as const }];
    const screen = mount(fakeClient({ environments }), `#/environments/${one!.name}`);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("tab", { name: "File" }));
    const panel = await screen.findByRole("tabpanel");
    await expect.poll(() => panel.textContent).toContain("run-1");
    expect(panel.textContent).toContain("Périmé : lu le");
    expect(screen.queryByRole("img", { name: /runs en cours/ })).toBeNull();
  });

  it("says when the environment is not known", async () => {
    const screen = mount(fakeClient(), "#/environments/nowhere");
    expect(await screen.findByText("Cet environnement n'est pas connu.")).toBeTruthy();
  });

  it.each(["#/environments", "#/environments/dev-server-1"])(
    "has no violation that axe can see without a browser on %s",
    async (hash) => {
      const screen = mount(fakeClient(), hash);
      await screen.findByRole("heading", { level: 1 });
      await screen.findAllByRole("table");
      expect(await axeViolations()).toEqual([]);
    },
  );
});
