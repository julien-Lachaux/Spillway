import type { Meta, StoryObj } from "@storybook/vue3-vite";

import SidebarBar from "../../src/components/SidebarBar.vue";
import { fixed, states } from "../story";

const meta: Meta = {
  title: "Composants complexes/SidebarBar",
  tags: ["stable", "v1.1.1"],
  parameters: { ...fixed, ...states },
};
export default meta;

/** Nothing ahead, both ways open, and the icon width. */
export const Bar: StoryObj = {
  render: () => ({
    components: { SidebarBar },
    setup: () => ({
      bars: [
        { forward: false, folded: false },
        { forward: true, folded: false },
        { forward: true, folded: true },
      ],
    }),
    template: `<div style="display: flex; gap: 24px; align-items: flex-start">
      <div v-for="(bar, at) in bars" :id="at === 0 ? 'sidebar' : undefined" :key="at" class="sidebar" :class="{ folded: bar.folded }" :style="{ '--sidebar-now': bar.folded ? '60px' : '228px' }">
        <SidebarBar :hidden="false" back :forward="bar.forward" :refreshing="false" />
      </div>
    </div>`,
  }),
};

/** The buttons under the pointer and with the focus. */
export const Reached: StoryObj = {
  render: () => ({
    components: { SidebarBar },
    template: `<div id="sidebar" class="sidebar"><SidebarBar :hidden="false" back forward :refreshing="false" /></div>`,
  }),
  parameters: {
    pseudo: { hover: [".sidebar-bar button:nth-of-type(2)"], focusVisible: [".sidebar-bar button:nth-of-type(3)"] },
  },
};
