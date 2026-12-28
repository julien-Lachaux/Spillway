import type { Meta, StoryObj } from "@storybook/vue3-vite";

import WindowControls from "../../src/components/WindowControls.vue";
import { fakeWindow } from "../../src/data/window";
import { fixed, states } from "../story";

const meta: Meta = {
  title: "Composants complexes/WindowControls",
  tags: ["stable", "v1.0.0"],
  parameters: { ...fixed, ...states },
};
export default meta;

/** Reduce, maximize and close. */
export const Buttons: StoryObj = {
  render: () => ({
    components: { WindowControls },
    setup: () => ({ frame: fakeWindow() }),
    template: `<div style="display: inline-flex"><WindowControls :frame="frame" /></div>`,
  }),
};

/** On a maximized window, the second button restores it. */
export const Maximized: StoryObj = {
  render: () => ({
    components: { WindowControls },
    setup: () => ({ frame: { ...fakeWindow(), isMaximized: () => Promise.resolve(true) } }),
    template: `<div style="display: inline-flex"><WindowControls :frame="frame" /></div>`,
  }),
};

/** Close lights up in red, under the pointer and with the focus. */
export const CloseLit: StoryObj = {
  render: () => ({
    components: { WindowControls },
    setup: () => ({
      light: (name: "is-hovered" | "is-focused") => (el: Element | null) =>
        el?.querySelector(".window-close")?.classList.add(name),
      frame: fakeWindow(),
    }),
    template: `
      <div style="display: inline-flex; gap: 24px; padding: 8px">
        <div :ref="light('is-hovered')"><WindowControls :frame="frame" /></div>
        <div :ref="light('is-focused')"><WindowControls :frame="frame" /></div>
      </div>`,
  }),
};
