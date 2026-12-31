import { screen, within } from "@testing-library/dom";
import type userEvent from "@testing-library/user-event";
import { createApp, type App as VueApp } from "vue";

import App from "../src/App.vue";
import type { DataClient } from "../src/data/client";
import type { AppWindow } from "../src/data/window";

const mounted: VueApp[] = [];

export function mount(client: DataClient, hash = "#/environments", frame?: AppWindow) {
  location.hash = hash;
  const root = document.body.appendChild(document.createElement("div"));
  const app = createApp(App, { client, frame });
  app.mount(root);
  mounted.push(app);
  return within(root);
}

export function unmountAll(): void {
  mounted.splice(0).forEach((app) => app.unmount());
  document.body.innerHTML = "";
}

/** Opens a drop-down and clicks the option of that name, as a user does. */
export async function choose(user: ReturnType<typeof userEvent.setup>, field: HTMLElement, name: string | RegExp): Promise<void> {
  await user.click(field);
  await user.click(await screen.findByRole("option", { name }));
}
