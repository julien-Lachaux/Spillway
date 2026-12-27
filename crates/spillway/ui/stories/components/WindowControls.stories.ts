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
