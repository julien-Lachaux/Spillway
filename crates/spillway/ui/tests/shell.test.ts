import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { fakeClient, type FakeData } from "../src/data/client";
import fake from "../src/data/fake.json";
import { defaultKeys, keysOf } from "../src/keys";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

// A history entry of an earlier test would give this one its depth.
beforeEach(() => history.replaceState(null, "", "#/nowhere"));
afterEach(() => {
  vi.useRealTimers();
  unmountAll();
  localStorage.clear();
});

const arrived = async (name: string) => {
  const found = await heading(name);
  await expect.poll(() => within(document.querySelector("main")!).queryByText("Chargement…")).toBeNull();
  return found;
};
const main = () => within(document.querySelector("main")!);
const heading = (name: string) => page.findByRole("heading", { level: 1, name });
const button = (name: string | RegExp) => page.getByRole("button", { name });
const back = () => button("Retour à l'écran précédent");
const unavailable = (name: string) => button(name).getAttribute("aria-disabled") === "true";
const focused = () => document.activeElement;

/** A workstation where nothing is set up: itself, and no project. */
const fresh = (more: Partial<FakeData> = {}) => {
  const local = (fake as unknown as FakeData).environments.filter((e) => e.name === "local");
  return fakeClient({ environments: local, projects: [], attention: [], github: null, ...more });
};

describe("the frame of the window", () => {
  it("has one bar for the window, with the logotype named once and the three buttons", async () => {
    mount(fakeClient(), "#/projects");
    await arrived("Projets");
    const bar = document.querySelector<HTMLElement>("header.topbar")!;
    expect(bar.getAttribute("data-tauri-drag-region")).toBe("deep");
    expect(page.getAllByRole("img", { name: "Spillway" })).toHaveLength(1);
    expect(within(bar).getByRole("group", { name: "Fenêtre" }).querySelectorAll("button")).toHaveLength(3);
    // The head of the menu, level with it, drags the window as well.
    expect(page.getByRole("group", { name: "Navigation et lecture" }).getAttribute("data-tauri-drag-region")).toBe("deep");
  });

  const edge = () => page.getByRole("separator", { name: "Largeur du menu" });
  const menu = () => page.getByRole("navigation", { name: "Sections" });

  it("folds the sidebar to its icons from its edge, and keeps it so on the next screen", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/projects");
    await arrived("Projets");
    expect(document.getElementById(edge().getAttribute("aria-controls")!)).toBe(menu());
    expect(edge().getAttribute("aria-valuetext")).toBe("228 pixels");
    edge().focus();
    await user.keyboard("{Enter}");
    expect(menu().classList.contains("folded")).toBe(true);
    expect(edge().getAttribute("aria-valuenow")).toBe("60");
    expect(edge().getAttribute("aria-valuetext")).toBe("Icônes seules");
    expect(await axeViolations()).toEqual([]);

    await user.click(within(menu()).getByRole("link", { name: "Runners" }));
    await arrived("Runners");
    expect(menu().classList.contains("folded")).toBe(true);
    edge().focus();
    await user.keyboard("{Enter}");
    expect(menu().style.getPropertyValue("--sidebar-now")).toBe("228px");
  });

  it("finds the sidebar as wide as it was left when the application starts again", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/projects");
    await arrived("Projets");
    edge().focus();
    await user.keyboard("{ArrowRight}");
    unmountAll();

    mount(fakeClient(), "#/projects");
    await arrived("Projets");
    expect(edge().getAttribute("aria-valuenow")).toBe("244");
  });
});

describe("back and breadcrumb", () => {
  it("goes back once a screen is behind, and forward once it was left", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/environments");
    await heading("Environnements");
    expect(unavailable("Retour à l'écran précédent")).toBe(true);
    expect(unavailable("Écran suivant")).toBe(true);
    expect(page.queryByRole("navigation", { name: "Fil d'Ariane" })).toBeNull();

    await user.click(await main().findByRole("link", { name: "dev-server-1" }));
    await heading("dev-server-1");
    const crumbs = within(page.getByRole("navigation", { name: "Fil d'Ariane" }));
    expect(crumbs.getByRole("link", { name: "Environnements" })).toBeTruthy();
    // The title below names the screen: the crumbs stop at its parent.
    expect(crumbs.queryByText("dev-server-1")).toBeNull();

    await user.click(back());
    await heading("Environnements");
    await expect.poll(() => unavailable("Retour à l'écran précédent")).toBe(true);
    await user.click(button("Écran suivant"));
    await heading("dev-server-1");
  });

  it.each([
    ["#/welcome", "Aperçu"],
    ["#/link-github", "Configuration"],
    ["#/deployment/local%2Facme%2Fdemo", "Projets"],
  ])("places %s under %s", async (hash, section) => {
    mount(fakeClient(), hash);
    const crumbs = await page.findByRole("navigation", { name: "Fil d'Ariane" });
    expect(within(crumbs).getByRole("link").textContent).toBe(section);
  });
});

it("shows the client version in the status bar and in the configuration", async () => {
  mount(fakeClient(), "#/configuration/versions");
  const bar = await page.findByRole("contentinfo", { name: "État des environnements" });
  await expect.poll(() => bar.textContent).toContain("spillway 0.1.0");
  expect(main().getByText("spillway (ce poste)")).toBeTruthy();
});

describe("a creation form", () => {
  it.each([
    ["#/tasks/new", "#/tasks", "Tâches"],
    ["#/add-environment", "#/environments", "Environnements"],
  ])("opened at %s closes onto its list", async (hash, list, name) => {
    const user = userEvent.setup();
    mount(fakeClient(), hash);
    await user.click(await page.findByRole("button", { name: "Annuler" }));
    await expect.poll(() => page.queryByRole("dialog")).toBeNull();
    expect(location.hash).toBe(list);
    expect(await heading(name)).toBeTruthy();
  });

  it("closed with Escape goes back where it was opened from", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/overview");
    await user.click(await page.findByRole("link", { name: "Nouvelle tâche" }));
    await page.findByRole("dialog", { name: "Nouvelle tâche" });
    await user.keyboard("{Escape}");
    await expect.poll(() => location.hash).toBe("#/overview");
    await expect.poll(() => page.queryByRole("dialog")).toBeNull();
  });
});

describe("the bell", () => {
  it("counts what is unread, lists it, and keeps what was just read", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/overview");
    const bell = await page.findByRole("button", { name: /^Notifications, \d+ non lues?$/ });
    const count = Number(/\d+/.exec(bell.getAttribute("aria-label")!)![0]);
    await user.click(bell);
    const popover = await page.findByRole("dialog", { name: /^Notifications,/ });
    const marks = within(popover).getAllByRole("button", { name: /^Marquer lue :/ });
    expect(marks.length).toBe(Math.min(count, 5));
    expect(await axeViolations()).toEqual([]);

    await user.click(marks[0]!);
    await expect.poll(() => bell.getAttribute("aria-label")).toContain(String(count - 1));
    expect(within(popover).getAllByRole("listitem").length).toBe(Math.min(count, 5));

    await user.keyboard("{Escape}");
    await expect.poll(() => page.queryByRole("dialog")).toBeNull();
    expect(focused()).toBe(bell);
  });

  it("closes once a link of it is followed, and the new screen takes the focus", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/overview");
    await user.click(await page.findByRole("button", { name: /^Notifications,/ }));
    await user.click(await page.findByRole("link", { name: "Voir toutes les notifications" }));
    const title = await heading("Notifications");
    await expect.poll(() => page.queryByRole("dialog")).toBeNull();
    await expect.poll(focused).toBe(title);
  });
});

describe("keys", () => {
  async function ready(hash = "#/overview") {
    mount(fakeClient(), hash);
    await page.findByRole("contentinfo");
    await expect.poll(() => main().queryByText("Chargement…")).toBeNull();
    return userEvent.setup();
  }

  it("opens a new task with t, but not in a field", async () => {
    const user = await ready("#/tasks");
    await user.click(main().getByLabelText("État"));
    await user.keyboard("t");
    expect(location.hash).toBe("#/tasks");
    (await heading("Tâches")).focus();
    await user.keyboard("t");
    expect(await heading("Nouvelle tâche")).toBeTruthy();
  });

  it("opens the shortcuts with ?, from elsewhere and again from there", async () => {
    const user = await ready();
    await user.keyboard("?");
    const part = await page.findByRole("heading", { level: 2, name: "Raccourcis clavier" });
    await expect.poll(focused).toBe(part);
    (await heading("Configuration")).focus();
    await user.keyboard("?");
    expect(focused()).toBe(part);
  });

  it("leaves to the operator a key given away before its action existed", () => {
    expect(keysOf({ help: "t" })).toMatchObject({ help: "t", "task-new": "" });
    expect(keysOf({ "go:journal": "t" })["task-new"]).toBe(defaultKeys["task-new"]);
    expect(keysOf({ "go:overview": "t", "go:journal": "z" })["go:overview"]).toBe("t");
  });

  it("gives to another action the key chosen before for one that is gone", async () => {
    const client = fakeClient();
    await client.saveConfiguration({ shortcuts: { "workspace-new": "x" } });
    const save = vi.spyOn(client, "saveConfiguration");
    mount(client, "#/configuration/shortcuts");
    const user = userEvent.setup();
    await user.click(await page.findByRole("button", { name: /Nouvelle tâche/ }));
    await user.clear(page.getByRole("textbox"));
    await user.type(page.getByRole("textbox"), "x{Enter}");
    expect(save).toHaveBeenCalledWith({ shortcuts: { "task-new": "x" } });
  });

  it("moves between the entries of a row menu with the arrows", async () => {
    const user = await ready("#/projects/demo-site");
    const [summary] = document.querySelectorAll<HTMLElement>(".row-menu summary");
    const menu = summary!.parentElement as HTMLDetailsElement;
    menu.open = true;
    const items = [...menu.querySelectorAll<HTMLElement>(".row-menu-items :is(button, a[href])")];
    summary!.focus();
    await user.keyboard("{ArrowDown}");
    expect(focused()).toBe(items[0]);
    await user.keyboard("{ArrowUp}");
    expect(focused()).toBe(items.at(-1));
    await user.keyboard("{ArrowDown}");
    expect(focused()).toBe(items[0]);
    await user.keyboard("{Escape}");
    expect(focused()).toBe(summary);
  });
});

describe("messages", () => {
  const failing = () => {
    const client = fakeClient();
    let fail = (_: Error) => {};
    client.retryTask = () => new Promise((_, reject) => (fail = reject));
    return { client, fail: (why: string) => fail(new Error(why)) };
  };
  const retry = async () => {
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    await user.click(await page.findByRole("button", { name: "Relancer la tâche" }));
    return user;
  };

  it("says what was done, for 5 seconds, unless closed or held", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    mount(fakeClient(), "#/environments/local");
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const check = await page.findByRole("button", { name: "Vérifier la connexion" });
    await user.click(check);
    const said = await page.findByText("Vérifications refaites.");
    expect(said.closest("[role=status]")).toBeTruthy();
    await user.hover(said);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(said.isConnected).toBe(true);
    await user.unhover(said);
    await vi.advanceTimersByTimeAsync(5100);
    expect(page.queryByText("Vérifications refaites.")).toBeNull();

    await user.click(button("Vérifier la connexion"));
    await page.findByText("Vérifications refaites.");
    await user.click(button("Fermer"));
    expect(page.queryByText("Vérifications refaites.")).toBeNull();
    expect(focused()).toBe(await heading("local"));
  });

  it("keeps a failure on its screen, without a message over it", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { client, fail } = failing();
    mount(client, "#/tasks/local%2Ft-2");
    await retry();
    fail("unreachable");
    expect((await page.findByRole("alert")).textContent).toContain("unreachable");
    expect(document.querySelector(".toast")).toBeNull();
  });

  it("alerts for 9 seconds of a failure whose screen was left", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { client, fail } = failing();
    mount(client, "#/tasks/local%2Ft-2");
    await retry();
    location.hash = "#/journal";
    await heading("Journal");
    fail("unreachable");
    const alert = await page.findByRole("alert");
    expect(alert.textContent).toContain("unreachable");
    await vi.advanceTimersByTimeAsync(8000);
    expect(alert.isConnected).toBe(true);
    await vi.advanceTimersByTimeAsync(1500);
    expect(alert.isConnected).toBe(false);
  });
});

describe("the first launch", () => {
  const title = "Bienvenue dans Spillway";
  const step = (name: string) => page.findByRole("heading", { level: 2, name });
  const bar = () => page.queryByRole("contentinfo", { name: "État des environnements" });

  it("opens on a workstation where nothing is set up, over the whole window", async () => {
    mount(fresh(), "#/overview");
    expect(await arrived(title)).toBeTruthy();
    expect(location.hash).toBe("#/welcome");
    expect(page.queryByRole("navigation", { name: "Sections" })).toBeNull();
    expect(bar()).toBeNull();
    expect(focused()).toBe(await heading(title));
  });

  it.each([
    ["it was finished", "#/overview", "Aperçu", true],
    ["another screen was asked for", "#/journal", "Journal", false],
  ])("does not open when %s", async (_, hash, title, closed) => {
    const client = fresh();
    if (closed) await client.saveConfiguration({ welcome: { closed: true, skipped: [] } });
    mount(client, hash);
    await arrived(title);
    await expect.poll(() => main().queryByText("Chargement…")).toBeNull();
    expect(location.hash).toBe(hash);
  });

  it("does not open where something is set up, and is offered while nothing remote is", async () => {
    mount(fakeClient(), "#/overview");
    await arrived("Aperçu");
    await expect.poll(() => main().queryByText("Chargement…")).toBeNull();
    expect(location.hash).toBe("#/overview");
    expect(main().queryByRole("link", { name: "Premiers pas" })).toBeNull();
    unmountAll();

    const client = fresh();
    await client.saveConfiguration({ welcome: { closed: true, skipped: [] } });
    mount(client, "#/overview");
    const link = await page.findByRole("link", { name: "Premiers pas" });
    expect(link.parentElement!.textContent!.trim()).toBe("Aucun projet pour l'instant. Premiers pas");
  });

  it("goes through the steps, skipping and going back, and is not opened again once finished", async () => {
    const user = userEvent.setup();
    const client = fresh();
    const save = vi.spyOn(client, "saveConfiguration");
    mount(client, "#/welcome");
    await arrived(title);
    await user.click(button("Continuer"));
    const second = await step("Liez votre compte GitHub");
    await expect.poll(focused).toBe(second);
    expect(location.hash).toBe("#/welcome/2");
    expect(save).toHaveBeenLastCalledWith({ welcome: { closed: false, skipped: [], step: "github" } });
    expect(await axeViolations()).toEqual([]);

    await user.click(button("Passer cette étape"));
    await step("Créez ou liez un premier projet");
    expect(save).toHaveBeenLastCalledWith({ welcome: { closed: false, skipped: ["github"], step: "project" } });
    expect(save).toHaveBeenCalledTimes(2);
    expect(main().getByText(/Étape 2 · passée/)).toBeTruthy();
    await user.click(button("← Précédent"));
    expect(await step("Liez votre compte GitHub")).toBeTruthy();
    await user.click(button("Continuer"));
    await step("Créez ou liez un premier projet");

    await user.click(button("Terminer sans projet"));
    await arrived("Aperçu");
    expect(save).toHaveBeenLastCalledWith({ welcome: { closed: true, skipped: ["github", "project"] } });
  });

  it.each([
    ["Continuer", []],
    ["Passer cette étape", ["environment"]],
  ])("opens again at the step it was left at, after « %s »", async (name, skipped) => {
    const user = userEvent.setup();
    const client = fresh();
    mount(client, "#/overview");
    await arrived(title);
    await user.click(button(name));
    await step("Liez votre compte GitHub");
    unmountAll();

    mount(client, "#/overview");
    await arrived(title);
    expect(await step("Liez votre compte GitHub")).toBeTruthy();
    expect(location.hash).toBe("#/welcome/2");
    expect((await client.configuration()).welcome).toEqual({ closed: false, skipped, step: "github" });
    // Going back is where it was left too.
    await user.click(button("← Précédent"));
    await step("Ajoutez un environnement");
    expect((await client.configuration()).welcome.step).toBe("environment");
  });

  it("opens again once an environment is there, until a project is or it is finished", async () => {
    const { environments } = fake as unknown as FakeData;
    const left = { ...fake.configuration, welcome: { closed: false, skipped: [], step: "github" } } as unknown as FakeData["configuration"];
    mount(fresh({ environments, configuration: left }), "#/overview");
    await arrived(title);
    expect(location.hash).toBe("#/welcome/2");
    unmountAll();

    const finished = { ...left, welcome: { ...left.welcome, closed: true } };
    for (const client of [fakeClient({ configuration: left }), fresh({ configuration: finished })]) {
      mount(client, "#/overview");
      await arrived("Aperçu");
      expect(location.hash).toBe("#/overview");
      unmountAll();
    }
  });

  it("keeps the first step when it is left to add an environment", async () => {
    const user = userEvent.setup();
    const client = fresh();
    mount(client, "#/welcome");
    await arrived(title);
    await user.click(main().getByRole("link", { name: "Ajouter un environnement" }));
    await expect.poll(async () => (await client.configuration()).welcome.step).toBe("environment");
  });

  it("goes on when the step cannot be kept", async () => {
    const user = userEvent.setup();
    const client = fresh();
    vi.spyOn(client, "saveConfiguration").mockRejectedValue(new Error("refused"));
    mount(client, "#/welcome");
    await arrived(title);
    await user.click(button("Continuer"));
    expect(await step("Liez votre compte GitHub")).toBeTruthy();
    expect(page.queryByRole("alert")).toBeNull();
  });

  it("says why a first project cannot be added yet", async () => {
    mount(fresh(), "#/welcome/3");
    await arrived(title);
    const add = await page.findByRole("button", { name: "Ajouter un projet" });
    expect(add.getAttribute("aria-disabled")).toBe("true");
    const reason = () =>
      document.getElementById(add.getAttribute("aria-describedby")!)!.textContent!.trim();
    await expect.poll(reason).toBe("Aucun compte GitHub n'est lié.");
    expect(main().queryByRole("link", { name: "Ajouter un projet" })).toBeNull();
  });

  it("asks for an environment as well when none can take a project", async () => {
    const [local] = (fake as unknown as FakeData).environments.filter((e) => e.name === "local");
    mount(fresh({ environments: [{ ...local!, status: "stale" }] }), "#/welcome/3");
    await arrived(title);
    expect(await main().findByText(/Il manque un environnement joignable/)).toBeTruthy();
  });

  it("offers the project once GitHub is linked", async () => {
    mount(fresh({ github: "octo-example" }), "#/welcome/3");
    await arrived(title);
    expect(await main().findByRole("link", { name: "Ajouter un projet" })).toBeTruthy();
    expect(main().getByText(/Étape 2 · faite/)).toBeTruthy();
  });
});

describe("a sidebar come from the edge", () => {
  const nav = () => document.querySelector<HTMLElement>("nav#sidebar")!;
  const peek = async () => {
    const user = userEvent.setup();
    localStorage.setItem("spillway.sidebar.hidden", "true");
    mount(fakeClient(), "#/projects");
    await arrived("Projets");
    await user.hover(document.querySelector<HTMLElement>(".edge")!);
    await expect.poll(() => nav().classList.contains("away")).toBe(false);
    return user;
  };
  const shows = () => button("Afficher le menu");

  it("gives its focus to the button that shows it, gone with Escape", async () => {
    const user = await peek();
    within(nav()).getByRole("button", { name: "Actualiser" }).focus();
    await user.keyboard("{Escape}");
    await expect.poll(focused).toBe(shows());
  });

  it("gives its focus to the button that shows it, gone after the pointer", async () => {
    const user = await peek();
    await user.hover(nav());
    within(nav()).getByRole("button", { name: "Actualiser" }).focus();
    await user.unhover(nav());
    await expect.poll(() => nav().classList.contains("away")).toBe(true);
    await expect.poll(focused).toBe(shows());
  });

  it("stays while the palette opened from it is there", async () => {
    const user = await peek();
    await user.click(within(nav()).getByRole("button", { name: /^Chercher ou agir/ }));
    await page.findByRole("dialog");
    nav().dispatchEvent(new PointerEvent("pointerleave"));
    await new Promise((done) => setTimeout(done, 500));
    expect(nav().classList.contains("away")).toBe(false);
    // Closed with the pointer elsewhere, nothing keeps it any more.
    await user.keyboard("{Escape}");
    await expect.poll(() => nav().classList.contains("away")).toBe(true);
    await expect.poll(focused).toBe(shows());
  });
});

describe("the first launch", () => {
  it("has no sidebar for Ctrl B to hide", async () => {
    const user = userEvent.setup();
    mount(fresh(), "#/welcome");
    await page.findByRole("heading", { level: 1 });
    await user.keyboard("{Control>}b{/Control}");
    expect(localStorage.getItem("spillway.sidebar.hidden")).not.toBe("true");
  });
});
