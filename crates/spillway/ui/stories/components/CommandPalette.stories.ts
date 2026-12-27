import type { Meta, StoryObj } from "@storybook/vue3-vite";
import { ref } from "vue";

import CommandPalette from "../../src/components/CommandPalette.vue";
import { fixed, framed } from "../story";

const meta: Meta = {
  title: "Composants complexes/CommandPalette",
  tags: ["stable", "v1.1.0"],
  parameters: { ...fixed, ...framed(420) },
};
export default meta;

/** The focus stays in the field: the arrows move the choice. */
export const Open: StoryObj = {
  render: () => ({
    components: { CommandPalette },
    setup: () => ({
      open: ref(true),
      entries: [
        { category: "Actions", label: "Nouvel atelier", href: "#/workspaces/new", keys: "n" },
        { category: "Navigation", label: "Environnements", href: "#/environments", keys: "g e" },
        { category: "Navigation", label: "Projets", href: "#/projects", keys: "g p" },
        { category: "Projets", label: "demo-site", href: "#/projects/demo-site" },
      ],
    }),
    template: `<CommandPalette v-model:open="open" :entries="entries" />`,
  }),
};
