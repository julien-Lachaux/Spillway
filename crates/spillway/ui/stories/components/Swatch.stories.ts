import type { Meta, StoryObj } from "@storybook/vue3-vite";
import { ref } from "vue";

import ColourSwatches from "../../src/components/ColourSwatches.vue";
import { accents, type Accent } from "../../src/display";
import { displayText } from "../../src/strings";
import { fixed } from "../story";

const meta: Meta = {
  title: "Composants basiques/Swatch",
  tags: ["stable", "v1.0.0"],
  parameters: fixed,
};
export default meta;

/** Each colour in its own light; the one chosen is pierced. */
export const Colours: StoryObj = {
  render: () => ({
    components: { ColourSwatches },
    setup: () => ({
      chosen: ref<Accent>("cyan"),
      options: accents.map((value) => ({ value, label: displayText.colours[value] })),
    }),
    template: `<ColourSwatches v-model="chosen" :options="options" aria-label="Couleur principale" />`,
  }),
};
