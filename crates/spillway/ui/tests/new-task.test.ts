import { within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { createApp, h, nextTick, reactive, type App } from "vue";

import { performKey } from "../src/actions";
import { fakeClient } from "../src/data/client";
import { linked } from "../src/model";
import NewTaskScreen from "../src/screens/NewTaskScreen.vue";
import { choose } from "./mount";

let app: App | undefined;
afterEach(() => {
  app?.unmount();
  document.body.innerHTML = "";
});

/** The form alone, so that what it is given can arrive after it opened. */
async function form() {
  const client = fakeClient();
  const orchestrators = await client.orchestrators();
  const environments = await client.listEnvironments();
  const projects = (await client.projects()).map((p) => linked(p, environments));
  const given = reactive({ client, orchestrators, projects: [] as typeof projects, defaultEnvironment: "" });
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
    given.defaultEnvironment = "dev-server-1";
    await nextTick();
    expect(field.textContent).toContain("Automatique");
    given.projects = projects;
    await nextTick();
    expect(field.textContent).toContain("dev-server-1");
  });

  it("is found for a project of a group, which the orchestrator names without it", async () => {
    const { given, projects, field } = await form();
    given.projects = projects.map((p) => ({ ...p, id: `site/${p.id}` }));
    given.defaultEnvironment = "dev-server-1";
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
    given.defaultEnvironment = "dev-server-1";
    given.projects = [...projects];
    await nextTick();
    expect(field.textContent).toContain("Automatique");
  });
});
