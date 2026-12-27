import { within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createApp, h, nextTick, reactive, type App } from "vue";

import { performKey, watchKey } from "../src/actions";
import { fakeClient } from "../src/data/client";
import type { EnvironmentSnapshot } from "../src/data/types";
import NewWorkspaceScreen from "../src/screens/NewWorkspaceScreen.vue";
import { choose } from "./mount";

let app: App | undefined;
afterEach(() => {
  app?.unmount();
  document.body.innerHTML = "";
});

/** The form alone, so that the environments can be read again while it is filled. */
async function form(places: Record<string, string[]>) {
  const client = fakeClient();
  const start = vi.spyOn(client, "startWorkspace");
  const model = (await client.listEnvironments()).find((e) => e.name === "local")!;
  const environments = (wanted: Record<string, string[]>): EnvironmentSnapshot[] =>
    Object.entries(wanted).map(([name, projects]) => ({
      ...model,
      name,
      workspaces: [],
      repositories: projects.map((project) => ({ ...model.repositories![0]!, project })),
    }));
  const given = reactive({ client, environments: environments(places) });
  const root = document.body.appendChild(document.createElement("div"));
  app = createApp({ render: () => h(NewWorkspaceScreen, given) });
  app.provide(performKey, async (action: () => Promise<void>) => action());
  app.provide(watchKey, async (action) => action());
  app.mount(root);
  const user = userEvent.setup();
  const page = within(document.body);
  const field = (name: string) => page.getByRole("combobox", { name });
  await user.type(page.getByRole("textbox", { name: "Branche" }), "feat/x");
  return {
    user,
    page,
    project: () => field("Projet"),
    environment: () => field("Environnement"),
    read: (wanted: Record<string, string[]>) => nextTick(() => (given.environments = environments(wanted))),
    send: () => user.click(page.getByRole("button", { name: "Créer l'atelier" })),
    asked: () => start.mock.calls.map(([one]) => `${one.environment}/${one.project}`),
  };
}

describe("where a new workspace goes", () => {
  it("stays what was shown when the environments are read again in another order", async () => {
    const { project, environment, read, send, asked } = await form({ one: ["demo-api"] });
    await read({ zero: ["another", "demo-api"], one: ["demo-api"] });
    expect(project().textContent).toContain("demo-api");
    expect(environment().textContent).toContain("one");
    await send();
    expect(asked()).toEqual(["one/demo-api"]);
  });

  it("is never another project when the chosen one goes away", async () => {
    const all = { one: ["demo-api"], two: ["demo-site"] };
    const { user, page, project, read, send, asked } = await form(all);
    await choose(user, project(), "demo-site");
    await read({ one: ["demo-api"] });
    expect(project().getAttribute("aria-invalid")).toBe("true");
    expect(project().getAttribute("aria-describedby")).toBe(page.getByRole("alert").id);
    await send();
    expect(asked()).toEqual([]);
    expect(document.activeElement).toBe(project());
    await read(all);
    expect(page.queryByRole("alert")).toBeNull();
    await send();
    expect(asked()).toEqual(["two/demo-site"]);
  });

  it("is never another environment when the chosen one goes away", async () => {
    const { user, page, environment, read, send, asked } = await form({ one: ["demo-api"], two: ["demo-api"] });
    await choose(user, environment(), /^two/);
    await read({ one: ["demo-api"] });
    expect(environment().getAttribute("aria-describedby")).toBe(page.getByRole("alert").id);
    await send();
    expect(asked()).toEqual([]);
    expect(document.activeElement).toBe(environment());
    await choose(user, environment(), /^one/);
    await send();
    expect(asked()).toEqual(["one/demo-api"]);
  });

  it("follows the project that is chosen", async () => {
    const { user, project, environment, send, asked } = await form({ one: ["demo-api"], two: ["demo-site"] });
    await choose(user, project(), "demo-site");
    expect(environment().textContent).toContain("two");
    await send();
    expect(asked()).toEqual(["two/demo-site"]);
  });
});
