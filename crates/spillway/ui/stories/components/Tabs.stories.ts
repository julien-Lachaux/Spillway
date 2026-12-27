import type { Meta, StoryObj } from "@storybook/vue3-vite";
import { ref } from "vue";

import FilterTabs from "../../src/components/FilterTabs.vue";
import TabGroup from "../../src/components/TabGroup.vue";
import { fixed, states } from "../story";

const meta: Meta = {
  title: "Composants basiques/Tabs",
  tags: ["stable", "v1.1.0"],
  parameters: { ...fixed, ...states },
};
export default meta;

/** The arrows go from one tab to the next. */
export const Tabs: StoryObj = {
  render: () => ({
    components: { TabGroup },
    setup: () => ({
      shown: ref("workspaces"),
      tabs: [
        { value: "workspaces", label: "Ateliers", count: 4 },
        { value: "runs", label: "Runs" },
        { value: "measures", label: "Mesures" },
      ],
    }),
    template: `<TabGroup v-model="shown" label="Contenu de dev-1" :tabs="tabs">
      <template #workspaces><p>Quatre ateliers.</p></template>
      <template #runs><p>Aucun run.</p></template>
      <template #measures><p>Aucune mesure.</p></template>
    </TabGroup>`,
  }),
};

/** One list, whole or narrowed: pressed buttons, since no view changes. */
export const Filter: StoryObj = {
  render: () => ({
    components: { FilterTabs },
    setup: () => ({
      chosen: ref("unread"),
      options: [
        { value: "unread", label: "Non lues (2)" },
        { value: "all", label: "Toutes (7)" },
      ],
    }),
    template: `<FilterTabs v-model="chosen" label="Notifications affichées" :options="options" />`,
  }),
};
