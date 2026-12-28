// A screen of the application, whole: its real components over the fake client. No story reaches
// Tauri or the network.
import type { StoryObj } from "@storybook/vue3-vite";
import { userEvent, waitFor, within } from "storybook/test";

import App from "../../src/App.vue";
import { fakeClient, type FakeData } from "../../src/data/client";
import { fakeWindow } from "../../src/data/window";
import type { Accent } from "../../src/display";
import { scenario, type Scenario } from "./scenarios";

/** What the operator does: presses a button or a link of that name, holds one, or fills a field. */
export type Gesture = string | RegExp | { held: string } | { field: string; value: string };

export const parameters = {
  layout: "fullscreen",
  controls: { disable: true },
  // A whole page: its landmarks and its title are checked too. The link that skips to the content is
  // outside them, on purpose.
  a11y: { config: { rules: [{ id: "region", selector: "body *:not(.skip)" }] } },
};

interface Options {
  scenario?: Scenario;
  data?: Partial<FakeData>;
  /** The main colour chosen in the settings. */
  accent?: Accent;
  /** The tasks whose agent works here when the window is closed. */
  working?: string[];
  /** What is done once the screen is shown, to reach the step to look at. */
  then?: Gesture[];
  /** The title of the section to look at, when it is under what the window shows. */
  at?: RegExp;
}

const WAIT = { timeout: 15_000 };

/** The screen at `hash`, called `name` in the list. */
export function screen(name: string, hash: string, options: Options = {}): StoryObj {
  const { then = [] } = options;
  return {
    name,
    render: () => ({
      components: { App },
      setup() {
        // The application reads its address when it starts.
        history.replaceState(null, "", hash);
        localStorage.setItem("spillway.display.accent", options.accent ?? "pink");
        return { frame: fakeWindow(options.working), client: fakeClient({ ...scenario(options.scenario ?? "normal"), ...options.data }, 60) };
      },
      template: `<div id="app"><App :client="client" :frame="frame" /></div>`,
    }),
    play: async ({ canvasElement }) => {
      // A dialog is at the end of the body, outside the story.
      const window = within(canvasElement.ownerDocument.body);
      await window.findAllByRole("heading", { level: 1 }, WAIT);
      for (const gesture of then) {
        if (typeof gesture === "string" || gesture instanceof RegExp) {
          const target = await waitFor(() => {
            const [found] = ["button", "link", "checkbox"].flatMap((role) => window.queryAllByRole(role, { name: gesture }));
            if (!found || found.getAttribute("aria-disabled") === "true") throw new Error(`no ${gesture}`);
            return found;
          }, WAIT);
          await userEvent.click(target);
        } else if ("held" in gesture) {
          // As a screen reader does, which cannot hold: the question comes at once.
          (await window.findByRole("button", { name: gesture.held }, WAIT)).click();
          await window.findByRole("alertdialog", {}, WAIT);
        } else {
          const field = await window.findByLabelText(gesture.field, {}, WAIT);
          await userEvent.clear(field);
          await userEvent.click(field);
          await userEvent.paste(gesture.value);
        }
      }
      if (options.at) (await window.findByRole("heading", { name: options.at }, WAIT)).scrollIntoView();
    },
  };
}
