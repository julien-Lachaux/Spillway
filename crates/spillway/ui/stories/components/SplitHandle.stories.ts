import type { Meta, StoryObj } from "@storybook/vue3-vite";

import SplitHandle from "../../src/components/SplitHandle.vue";
import { fixed, states } from "../story";

const meta: Meta = {
  title: "Composants basiques/SplitHandle",
  tags: ["stable", "v1.0.0"],
  parameters: { ...fixed, ...states },
};
export default meta;

/** The edge of a panel: at rest, hovered and focused. */
export const Edge: StoryObj = {
  render: () => ({
    components: { SplitHandle },
    setup: () => ({ states: ["", "is-hovered", "is-focused"] }),
    template: `<div style="display: flex; gap: 40px">
      <div v-for="(state, at) in states" :id="'panel-' + at" :key="at" class="sidebar" style="height: 120px">
        <SplitHandle :class="state" :controls="'panel-' + at" label="Largeur du menu" :value="228" :min="60" :max="280" value-text="228 pixels" />
      </div>
    </div>`,
  }),
};
