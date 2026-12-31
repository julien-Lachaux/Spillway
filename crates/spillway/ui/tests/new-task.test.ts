import { within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createApp, h, nextTick, reactive, type App } from "vue";

import { performKey } from "../src/actions";
import { fakeClient } from "../src/data/client";
import type { Configuration } from "../src/data/types";
import { linked } from "../src/model";
import NewTaskScreen from "../src/screens/NewTaskScreen.vue";
import { choose } from "./mount";

let app: App | undefined;
afterEach(() => {
  app?.unmount();
  document.body.innerHTML = "";
});

const preferred = { ...(await fakeClient().configuration()), defaults: { orchestrator: "", execution: "dev-server-1" } };

/** The form alone, so that what it is given can arrive after it opened. */
async function form() {
  const client = fakeClient();
  const orchestrators = await client.orchestrators();
  const environments = await client.listEnvironments();
  const projects = (await client.projects()).map((p) => linked(p, environments));
  const given = reactive({ client, orchestrators, projects: [] as typeof projects, configuration: null as Configuration | null });
  const root = document.body.appendChild(document.createElement("div"));
  app = createApp({ render: () => h(NewTaskScreen, given) });
  app.provide(performKey, async (action: () => Promise<void>) => action());
  app.mount(root);
  const field = within(root).getByRole("combobox", { name: "Environnement d'exécution" });
  return { given, projects, field };
}

describe("the preferred environment of a new task", () => {
  it("is selected when the configuration and the projects are read after the form opened", async () => {
    const { given, projects, field } = await form();
    expect(field.textContent).toContain("Automatique");
    given.configuration = preferred;
    await nextTick();
    expect(field.textContent).toContain("Automatique");
    given.projects = projects;
    await nextTick();
    expect(field.textContent).toContain("dev-server-1");
  });

  it("is found for a project of a group, which the orchestrator names without it", async () => {
    const { given, projects, field } = await form();
    given.projects = projects.map((p) => ({ ...p, id: `site/${p.id}` }));
    given.configuration = preferred;
    await nextTick();
    expect(field.textContent).toContain("dev-server-1");
  });

  it("does not replace a choice already made", async () => {
    const user = userEvent.setup();
    const { given, projects, field } = await form();
    given.projects = projects;
    await nextTick();
    await choose(user, field, "Automatique");
    await choose(user, field, "dev-server-1");
    await choose(user, field, "Automatique");
    given.configuration = preferred;
    given.projects = [...projects];
    await nextTick();
    expect(field.textContent).toContain("Automatique");
  });
});

describe("the project of a new task", () => {
  /** The form filled, with `project` chosen and its highest level approved. */
  async function filled(project: string) {
    const user = userEvent.setup();
    const { given } = await form();
    const create = vi.spyOn(given.client, "createTask");
    const before = given.orchestrators[0]!;
    const run = (...projects: string[]) =>
      nextTick(() => (given.orchestrators = projects.length ? [{ ...before, state: "running", projects }] : []));
    await run("demo-api", "demo-site");
    const page = within(document.body);
    const field = page.getByRole("combobox", { name: "Projet" });
    if (project !== "demo-api") await choose(user, field, new RegExp(`^${project} `));
    await user.type(page.getByLabelText("Titre"), "Title");
    await user.type(page.getByLabelText("Consignes"), "Do it");
    const send = () => user.click(page.getByRole("button", { name: "Créer la tâche" }));
    return { user, page, field, create, run, send };
  }

  it.each(["demo-api", "demo-site"])("stays %s when the list is read again with another one first", async (project) => {
    const { field, create, run, send } = await filled(project);
    await run("another", "demo-api", "demo-site");
    expect(field.textContent).toContain(`${project} (`);
    await send();
    expect(create.mock.calls.map(([task]) => task.project)).toEqual([project]);
  });

  it("is never replaced by another one when it goes away", async () => {
    const { user, page, field, create, run, send } = await filled("demo-api");
    await run("demo-site");
    expect(field.getAttribute("aria-invalid")).toBe("true");
    const why = page.getByRole("alert");
    expect(field.getAttribute("aria-describedby")).toBe(why.id);
    await send();
    expect(create).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(field);
    // Back, or another one chosen by hand: the form goes on, with what was typed.
    await run("demo-api", "demo-site");
    expect(page.queryByRole("alert")).toBeNull();
    await run("demo-site");
    await choose(user, field, /^demo-site /);
    await send();
    expect(create.mock.calls.map(([task]) => [task.project, task.title])).toEqual([["demo-site", "Title"]]);
  });
});
