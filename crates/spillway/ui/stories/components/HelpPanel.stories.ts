import type { Meta, StoryObj } from "@storybook/vue3-vite";
import { ref } from "vue";

import { fakeClient } from "../../src/data/client";
import HelpPanel from "../../src/documentation/HelpPanel.vue";
import type { Place } from "../../src/documentation/pages";
import { fixed, framed } from "../story";

const meta: Meta = {
  title: "Composants complexes/HelpPanel",
  tags: ["stable", "v1.0.2"],
  parameters: { ...fixed, ...framed(560) },
};
export default meta;

/** The guide of the application itself, in its language. */
export const Panel: StoryObj = {
  render: () => ({
    components: { HelpPanel },
    setup: () => ({
      client: fakeClient(),
      place: ref<Place>({ page: "guide/workspaces", part: null }),
    }),
    template: `<HelpPanel :client="client" :place="place" version="0.1.0" full @go="(to) => (place = to)" />`,
  }),
};
