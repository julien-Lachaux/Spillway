import { waitFor, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { fakeClient } from "../src/data/client";
import { axeViolations } from "./axe";
import { choose, mount, unmountAll } from "./mount";

afterEach(unmountAll);

describe("an environment and its clones", () => {
  it("shows the pinned host key of a remote environment", async () => {
    const screen = mount(fakeClient(), "#/environments/dev-server-1");
    expect(await screen.findByText("SHA256:made-up-host-key-of-dev-server-1")).toBeTruthy();
  });

  it("checks a deploy key when asked, with the keyboard", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/projects/demo-api");
    const button = await screen.findByRole("button", { name: "Tester la clé de demo-api sur dev-server-1" });
    button.focus();
    await user.keyboard("{Enter}");
    expect(await within(button.closest("td")!).findByText("Active")).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
  });

  it("says how to replace a revoked key, and offers no check where nothing answers", async () => {
    const client = fakeClient();
    client.checkKey = () => Promise.resolve("revoked");
    const user = userEvent.setup();
    const screen = mount(client, "#/projects/demo-api");
    await user.click(await screen.findByRole("button", { name: "Tester la clé de demo-api sur dev-server-1" }));
    expect(await screen.findByText(/spillway project key .+ --env dev-server-1 --rotate/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Tester la clé de demo-api sur dev-server-2" })).toBeNull();
  });
});

describe("a workspace", () => {
  it("opens on its information and names the task it serves", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/workspaces/dev-server-1%2Fdemo-site-feat-search");
    expect(await screen.findByRole("link", { name: "Add a search field" })).toBeTruthy();
    expect(screen.queryByRole("log")).toBeNull();
    screen.getByRole("tab", { name: "Informations" }).focus();
    await user.keyboard("{ArrowRight}");
    await waitFor(() => expect(screen.getByRole("tab", { name: "Journaux" }).getAttribute("aria-selected")).toBe("true"));
    expect(screen.getByRole("heading", { level: 2, name: "Journaux" })).toBeTruthy();
  });

  it("says when it was made by hand", async () => {
    const client = fakeClient();
    const { items } = await client.tasks();
    client.tasks = () => Promise.resolve({ items, missing: [] });
    const screen = mount(client, "#/workspaces/local%2Fdemo-site-fix-login");
    expect(await screen.findByText("Aucune (atelier créé à la main)")).toBeTruthy();
    unmountAll();
    const unsure = mount(fakeClient(), "#/workspaces/local%2Fdemo-site-fix-login");
    expect(await unsure.findByText(/^Aucune connue ; sans réponse : /)).toBeTruthy();
  });

  it("opens on the logs when it failed, or when they were asked for", async () => {
    const failed = mount(fakeClient(), "#/workspaces/dev-server-1%2Fdemo-site-feat-export");
    expect((await failed.findByRole("tab", { name: "Journaux" })).getAttribute("aria-selected")).toBe("true");
    expect(failed.getByText(/puis relancez le démarrage/)).toBeTruthy();
    unmountAll();
    const asked = mount(fakeClient(), "#/workspaces/local%2Fdemo-site-fix-login/logs");
    expect((await asked.findByRole("tab", { name: "Journaux" })).getAttribute("aria-selected")).toBe("true");
  });
});

describe("the filters of the workspaces", () => {
  it("are cleared by one button, which leaves the focus on the first", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/workspaces");
    await choose(user, await screen.findByLabelText("Environnement"), "local");
    await choose(user, screen.getByLabelText("Projet"), "demo-api");
    await user.click(screen.getByRole("button", { name: "Effacer les filtres" }));
    const environment = screen.getByLabelText("Environnement");
    expect(environment.textContent?.trim()).toBe("Tous les environnements");
    await waitFor(() => expect(document.activeElement).toBe(environment));
  });

  it("narrows the logs of a workspace to one source", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/workspaces/local%2Fdemo-site-fix-login/logs");
    const log = await screen.findByRole("log");
    await user.click(screen.getByLabelText("Source"));
    const first = screen.getAllByRole("option")[1]!.firstElementChild!.textContent!;
    await user.click(screen.getByRole("option", { name: first }));
    expect(log.textContent).toContain(first);
  });
});
