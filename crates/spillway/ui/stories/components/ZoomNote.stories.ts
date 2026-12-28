import type { Meta, StoryObj } from "@storybook/vue3-vite";

import ZoomNote from "../../src/components/ZoomNote.vue";
import { fixed, framed } from "../story";

const meta: Meta = {
  title: "Composants basiques/ZoomNote",
  tags: ["stable", "v1.0.0"],
  parameters: { ...fixed, ...framed(140) },
};
export default meta;

/** Under the bar of the window, in its middle. */
export const Shown: StoryObj = {
  render: () => ({
    components: { ZoomNote },
    template: `<div style="height: 110px"><ZoomNote :zoom="110" shown /></div>`,
  }),
};
