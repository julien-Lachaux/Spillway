import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient } from "../src/data/client";
import fake from "../src/data/fake.json";
import { defaultKeys, keysOf, refusal } from "../src/keys";
import { axeViolations } from "./axe";
import { choose, mount, unmountAll } from "./mount";

afterEach(unmountAll);

const main = () => within(document.querySelector("main")!);
const title = (name: string) => page.findByRole("heading", { level: 1, name });

describe("the new screens", () => {
  it.each(["#/groups", "#/notifications", "#/tasks/new", "#/welcome", "#/orchestrator", "#/configuration"])(
    "has no violation that axe can see without a browser on %s",
    async (hash) => {
      mount(fakeClient(), hash);
      await page.findByRole("heading", { level: 1 });
      expect(await axeViolations()).toEqual([]);
    },
  );

  it("gathers the projects of a group, and lists the others", async () => {
    mount(fakeClient(), "#/groups");
    const row = (await page.findByRole("rowheader", { name: /^tools/ })).closest("tr")!;
    expect(within(row).getByRole("link", { name: "tools/demo-cli" })).toBeTruthy();
    expect(main().getByRole("link", { name: "demo-api" })).toBeTruthy();
  });

  it("shows the unread notifications, and marks them all as read", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    mount(client, "#/notifications");
    await user.click(await page.findByRole("button", { name: "Tout marquer comme lu" }));
    expect(await page.findByText("Aucune notification non lue.")).toBeTruthy();
    expect((await client.attention()).every((i) => i.read)).toBe(true);
    expect((await client.notices()).items.every((i) => i.read)).toBe(true);
    await user.click(page.getByRole("button", { name: /^Toutes/ }));
    expect(main().getAllByRole("button", { name: /^Marquer non lue : / }).length).toBeGreaterThan(1);
  });

  it("shows the first launch one step at a time, without the command line", async () => {
    mount(fakeClient(), "#/welcome");
    await title("Bienvenue dans Spillway");
    expect((await page.findByRole("heading", { level: 2 })).textContent).toBe("Ajoutez un environnement");
    expect(page.queryByText(/spillway github link/)).toBeNull();
  });

});

describe("a notification that cannot be marked as read", () => {
  const refusing = () => ({
    ...fakeClient(),
    markRead: () => Promise.reject(new Error("local_data")),
  });

  it("says so, for one and for all", async () => {
    const user = userEvent.setup();
    mount(refusing(), "#/notifications");
    await user.click((await page.findAllByRole("button", { name: /^Marquer lue/ }))[0]!);
    expect((await page.findByRole("alert")).textContent).toContain("local_data");
    await user.click(page.getByRole("button", { name: "Tout marquer comme lu" }));
    await expect.poll(() => page.getAllByRole("alert").length).toBe(2);
  });
});

describe("a new task", () => {
  async function fill(user: ReturnType<typeof userEvent.setup>) {
    await user.type(await page.findByLabelText("Titre"), "Add a footer");
    await user.type(page.getByLabelText("Consignes"), "Made-up instructions.");
  }

  it("is created on the orchestrator of its project, then shown", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    mount(client, "#/tasks/new");
    await fill(user);
    await user.click(page.getByRole("button", { name: "Créer la tâche" }));
    expect(await title("Add a footer")).toBeTruthy();
    const created = (await client.tasks()).items.at(-1)!;
    expect(created.orchestrator).toBe("local");
    expect(created.task).toMatchObject({ level: 2, type: "code", environment: "automatic" });
  });

  it("waits for an approval at the top level", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/tasks/new");
    await fill(user);
    await choose(user, page.getByLabelText("Niveau"), "5 · critique");
    await user.click(page.getByRole("button", { name: "Créer la tâche" }));
    expect(await page.findByRole("button", { name: "Valider le niveau 5" })).toBeTruthy();
  });

  it("cannot be created when no orchestrator runs", async () => {
    mount(fakeClient({ orchestrators: [] }), "#/tasks/new");
    expect(await page.findByRole("region", { name: "Avant de lancer une tâche" })).toBeTruthy();
    expect(page.queryByRole("button", { name: "Créer la tâche" })).toBeNull();
  });
});

describe("the place of a project's orchestrator", () => {
  it("asks first, then shows it on the other orchestrator", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    mount(client, "#/orchestrator/projects");
    await user.click(await page.findByRole("button", { name: "Service sur dev-server-1 : déplacer demo-site" }));
    const dialog = await page.findByRole("alertdialog");
    expect(within(dialog).getByText("1 tâche en cours")).toBeTruthy();
    await user.click(within(dialog).getByRole("checkbox"));
    await user.click(within(dialog).getByRole("button", { name: "Basculer" }));
    expect(await page.findByText("Orchestrateur de demo-site : service sur dev-server-1.")).toBeTruthy();
    const [, other] = await client.orchestrators();
    expect(other!.projects).toEqual(["demo-site"]);
    const moved = (await client.tasks()).items.filter((t) => t.orchestrator === "dev-server-1");
    // The one that was running waits again.
    expect(moved.map((t) => t.task.state)).not.toContain("running");
    expect(moved.length).toBeGreaterThan(0);
  });

  it("is not offered when the other orchestrators are silent", async () => {
    const orchestrators = fake.orchestrators.filter((o) => o.environment !== "dev-server-1");
    mount(fakeClient({ orchestrators } as never), "#/orchestrator/projects");
    await page.findByRole("link", { name: "demo-site" });
    expect(page.queryByRole("button", { name: /: déplacer/ })).toBeNull();
  });

  it("says that no project has one, which is not that there is no project", async () => {
    const orchestrators = fake.orchestrators.map((o) => ({ ...o, projects: [], stopped: [] }));
    mount(fakeClient({ orchestrators } as never), "#/orchestrator/projects");
    const title = await page.findByRole("heading", { name: "Aucun projet confié à un orchestrateur" });
    const empty = within(title.closest<HTMLElement>(".empty")!);
    expect(empty.getByText("Démarrez un orchestrateur, puis confiez-lui un projet depuis la page de ce projet.")).toBeTruthy();
    await userEvent.setup().click(empty.getByRole("link", { name: "Aller aux projets" }));
    expect(await page.findByRole("link", { name: "demo-site" })).toBeTruthy();
  });

  const stopSite = { name: "Arrêté : arrêter l'orchestrateur de demo-site" };

  it("stops one project once its tasks at work are agreed on, then starts it again", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const stop = vi.spyOn(client, "stopProject");
    mount(client, "#/orchestrator/projects");
    await user.click(await page.findByRole("button", stopSite));
    let dialog = await page.findByRole("alertdialog");
    const confirm = within(dialog).getByRole("button", { name: "Arrêter l'orchestrateur" });
    expect(confirm.getAttribute("aria-disabled")).toBe("true");
    await user.click(confirm);
    expect(stop).not.toHaveBeenCalled();
    await user.click(within(dialog).getByRole("checkbox"));
    await user.click(within(dialog).getByRole("button", { name: "Arrêter l'orchestrateur" }));
    expect(await page.findByText("Orchestrateur de demo-site : arrêté.")).toBeTruthy();
    expect(stop).toHaveBeenCalledWith("local", "demo-site", true);
    const [local] = await client.orchestrators();
    expect([local!.projects.length, local!.stopped]).toEqual([3, ["demo-site"]]);
    expect(page.getByText(/ne sont pas distribuées/)).toBeTruthy();
    await vi.waitFor(() => expect(document.activeElement?.textContent).toBe("Arrêté"));

    await user.click(page.getByRole("button", { name: "Poste de travail : relancer demo-site" }));
    dialog = await page.findByRole("alertdialog");
    await user.click(within(dialog).getByRole("button", { name: "Basculer" }));
    expect(await page.findByText("Orchestrateur de demo-site : poste de travail.")).toBeTruthy();
    expect((await client.orchestrators())[0]!.stopped).toEqual([]);
  });

  it("asks for no agreement when nothing is at work", async () => {
    const user = userEvent.setup();
    const client = fakeClient({ tasks: [] } as never);
    const stop = vi.spyOn(client, "stopProject");
    mount(client, "#/orchestrator/projects");
    await user.click(await page.findByRole("button", stopSite));
    const dialog = await page.findByRole("alertdialog");
    expect(within(dialog).queryByRole("checkbox")).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: "Arrêter l'orchestrateur" }));
    await vi.waitFor(() => expect(stop).toHaveBeenCalledWith("local", "demo-site", false));
  });

  it("says why when the orchestrator refuses", async () => {
    const user = userEvent.setup();
    const client = fakeClient({ tasks: [] } as never);
    client.stopProject = async () => {
      throw new Error("tasks_running");
    };
    mount(client, "#/orchestrator/projects");
    await user.click(await page.findByRole("button", stopSite));
    await user.click(within(await page.findByRole("alertdialog")).getByRole("button", { name: "Arrêter l'orchestrateur" }));
    expect((await page.findByRole("alert")).textContent).toContain("tasks_running");
  });

  it("changes nothing on an orchestrator that does not run", async () => {
    const orchestrators = fake.orchestrators.map((o) => ({ ...o, state: "stopped" }));
    mount(fakeClient({ orchestrators } as never), "#/orchestrator/projects");
    const button = await page.findByRole("button", stopSite);
    expect(button.getAttribute("aria-disabled")).toBe("true");
    expect(page.getAllByText(/ne répond pas ou ne tourne pas/).length).toBe(3);
  });

  it("shows a project stopped alone as such on the other screens", async () => {
    const orchestrators = fake.orchestrators.map((o) =>
      o.environment === "local" ? { ...o, stopped: ["demo-site"] } : o,
    );
    const client = () => fakeClient({ orchestrators } as never);
    mount(client(), "#/orchestrator/processes");
    const row = (await page.findByRole("link", { name: "Poste de travail" })).closest("tr")!;
    expect(within(row).queryByText("demo-site")).toBeNull();
    expect(within(row).getByText("demo-api")).toBeTruthy();
    unmountAll();
    mount(client(), "#/rules/demo-site");
    expect(await page.findByText(/L'orchestrateur de demo-site est arrêté\./)).toBeTruthy();
    unmountAll();
    mount(client(), "#/projects/demo-site");
    const manage = await page.findByRole("link", { name: "Gérer l'orchestrateur du projet" });
    expect(manage.closest("dd")!.textContent).toContain("Arrêté");
  });
});

describe("the configuration", () => {
  it("changes a threshold, and what needs attention follows", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    mount(client, "#/configuration/alerts");
    const memory = await page.findByLabelText("Seuil Mémoire (%)");
    await user.clear(memory);
    await user.type(memory, "95");
    await user.click(page.getByRole("button", { name: "Enregistrer les seuils" }));
    expect(await page.findByText("Seuils enregistrés.")).toBeTruthy();
    expect((await client.attention()).some((i) => i.type === "memory")).toBe(false);
  });

  it("tests the providers only when asked", async () => {
    const user = userEvent.setup();
    const providers = [{ provider: "example", environment: "local", configured: true, responds: null }];
    mount(fakeClient({ configuration: { ...fake.configuration, providers } } as never), "#/configuration/providers");
    expect(await page.findByText("Non testé")).toBeTruthy();
    await user.click(page.getByRole("button", { name: "Tester les fournisseurs" }));
    expect(await page.findByText("Fournisseurs testés.")).toBeTruthy();
    expect(page.queryByText("Non testé")).toBeNull();
  });

  it("changes the letter of a section, and refuses one that is taken", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    mount(client, "#/configuration/shortcuts");
    const open = async () => {
      await user.click(await page.findByRole("button", { name: "Modifier : Aller à Environnements" }));
      return page.findByLabelText("Touche pour Aller à Environnements");
    };
    const field = await open();
    await user.type(field, "a{Enter}", { initialSelectionStart: 0, initialSelectionEnd: 1 });
    expect((await page.findByRole("alert")).textContent).toContain("déjà prise");
    expect((field as HTMLInputElement).value).toBe("e");

    await user.type(field, "z{Enter}", { initialSelectionStart: 0, initialSelectionEnd: 1 });
    expect(await page.findByText(/Touche « z » enregistrée/)).toBeTruthy();
    expect((await client.configuration()).shortcuts).toEqual({ "go:environments": "z" });
    const edit = page.getByRole("button", { name: "Modifier : Aller à Environnements" });
    await expect.poll(() => document.activeElement).toBe(edit);
    // Shortcuts are ignored in a field.
    (document.activeElement as HTMLElement).blur();
    await user.keyboard("gz");
    expect(await title("Environnements")).toBeTruthy();
  });

  it("keeps a usable key for each action", () => {
    const keys = keysOf({});
    expect(refusal(keys, "go:journal", "1")).toEqual({ invalid: true });
    expect(refusal(keys, "palette", "g")).toEqual({ invalid: true });
    expect(refusal(keys, "go:journal", "a")).toEqual({ taken: "go:overview" });
    // A letter after `g` and a key alone do not clash.
    expect(refusal(keys, "task-new", "a")).toBeNull();
    expect(new Set(Object.values(defaultKeys)).size).toBeGreaterThan(10);
  });
});

const labelOf = (one: HTMLElement) => document.getElementById(one.getAttribute("aria-labelledby")!)!.textContent;

describe("the command palette", () => {
  it("opens with Ctrl K, filters without accents, and goes there with Enter", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/overview");
    await title("Aperçu");
    await user.keyboard("{Control>}k{/Control}");
    const field = await page.findByRole("combobox");
    await user.type(field, "activite");
    expect(page.getAllByRole("option").map((o) => o.textContent?.trim())).toEqual(["Activité"]);
    await user.keyboard("{Enter}");
    const heading = await title("Activité");
    expect(page.queryByRole("combobox")).toBeNull();
    await expect.poll(() => document.activeElement).toBe(heading);
  });

  const names = (all: HTMLElement[]) => all.map((one) => one.querySelector("span")!.textContent);

  it("lists what it finds by category, which its entries do not repeat", async () => {
    mount(fakeClient(), "#/overview");
    await title("Aperçu");
    await userEvent.setup().keyboard("{Control>}k{/Control}");
    const list = await page.findByRole("listbox", { name: "Résultats" });
    const groups = ["Actions", "Navigation", "Environnements", "Projets", "Ateliers", "Tâches", "Documentation"];
    expect(within(list).getAllByRole("group").map((one) => labelOf(one))).toEqual(groups);
    const under = (name: string) => names(within(within(list).getByRole("group", { name })).getAllByRole("option"));
    expect(under("Actions")).toContain("Nouvelle tâche");
    expect(under("Navigation")).toContain("Aperçu");
    expect(under("Environnements")).toContain("local");
    expect(under("Projets")).toContain("demo-site");
    expect(under("Ateliers")).toContain("demo-site-fix-login (local)");
    expect(under("Documentation")).toContain("Démarrer");
    for (const name of groups) expect(under(name).some((entry) => entry!.includes(" : ") && entry!.startsWith(name.slice(0, 5)))).toBe(false);
  });

  it("finds all that a category holds by its name, and narrows it with another word", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/overview");
    await title("Aperçu");
    await user.keyboard("{Control>}k{/Control}");
    const field = await page.findByRole("combobox");
    await user.type(field, "ENVIRONNEMENTS");
    const group = page.getByRole("group", { name: "Environnements" });
    expect(names(within(group).getAllByRole("option"))).toEqual(fake.environments.flatMap((e) => e.name ?? []));
    await user.clear(field);
    await user.type(field, "  projet site ");
    expect(names(page.getAllByRole("option"))).toEqual(["demo-site"]);
    expect(page.getByText("1 résultat").getAttribute("role")).toBe("status");
    await user.type(field, "zzz");
    expect(page.queryAllByRole("group")).toEqual([]);
    expect(field.getAttribute("aria-activedescendant")).toBeNull();
  });

  it("goes from a category to the next with the arrows, and around", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/overview");
    await title("Aperçu");
    await user.keyboard("{Control>}k{/Control}");
    const field = await page.findByRole("combobox");
    const chosen = () => document.getElementById(field.getAttribute("aria-activedescendant")!)!;
    const actions = within(page.getByRole("group", { name: "Actions" })).getAllByRole("option");
    await user.keyboard("{ArrowDown}".repeat(actions.length));
    expect(labelOf(chosen().closest<HTMLElement>('[role="group"]')!)).toBe("Navigation");
    expect(chosen().getAttribute("aria-selected")).toBe("true");
    await user.keyboard("{ArrowUp}");
    expect(chosen()).toBe(actions.at(-1));
    await user.keyboard("{ArrowUp}".repeat(actions.length));
    expect(chosen()).toBe(page.getAllByRole("option").at(-1));
  });

  it("shows a title as text, whatever it holds", async () => {
    const title = "<img src=x onerror=alert(1)>";
    const tasks = fake.tasks.map((one, at) => (at ? one : { ...one, task: { ...one.task, title } }));
    mount(fakeClient({ tasks } as never), "#/overview");
    await page.findByRole("heading", { level: 1 });
    await userEvent.setup().keyboard("{Control>}k{/Control}");
    const group = await page.findByRole("group", { name: "Tâches" });
    expect(names(within(group).getAllByRole("option"))).toContain(title);
    expect(group.querySelector("img")).toBeNull();
  });

  it("moves with the arrows, and closes with Escape", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/overview");
    const search = await page.findByRole("button", { name: "Chercher ou agir" });
    await user.click(search);
    const field = await page.findByRole("combobox");
    await user.keyboard("{ArrowDown}");
    expect(field.getAttribute("aria-activedescendant")).toBe(page.getAllByRole("option")[1]!.id);
    expect(await axeViolations()).toEqual([]);
    await user.keyboard("{Escape}");
    await expect.poll(() => document.activeElement).toBe(search);
  });

  it("opens with its key, unless the shortcuts are off; Ctrl K always works", async () => {
    const user = userEvent.setup();
    const off = { ...fake.configuration, shortcuts_enabled: false };
    mount(fakeClient({ configuration: off } as never), "#/overview");
    await title("Aperçu");
    await user.keyboard("/");
    await user.keyboard("t");
    expect(page.queryByRole("combobox")).toBeNull();
    expect(location.hash).toBe("#/overview");
    await user.keyboard("{Control>}k{/Control}");
    expect(await page.findByRole("combobox")).toBeTruthy();
  });
});

describe("the status bar", () => {
  it("sums up each environment and the tasks", async () => {
    mount(fakeClient(), "#/overview");
    const bar = await page.findByRole("contentinfo", { name: "État des environnements" });
    expect(bar.textContent).toContain("local 2/4 ateliers");
    expect(bar.textContent).toContain("dev-server-2 injoignable");
    expect(bar.textContent).toContain("Orchestrateur : 1 en cours, 1 en attente");
  });
});

it("words a notification's actions on their screen, and dots the unread ones", async () => {
  mount(fakeClient(), "#/notifications");
  const name = "Environnement dev-server-2 injoignable";
  const button = await page.findByRole("button", { name: `Marquer lue : ${name}` });
  const row = button.closest("li")!;
  expect(row.querySelector(".unread-dot")!.getAttribute("data-unread")).toBe("true");
  expect(page.getByRole("link", { name: `Ouvrir : ${name}` }).textContent).toBe("Ouvrir");
});
