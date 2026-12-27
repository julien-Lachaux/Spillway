import type { Meta, StoryObj } from "@storybook/vue3-vite";
import { ref } from "vue";

import CommandPalette from "../../src/components/CommandPalette.vue";
import { fixed, framed } from "../story";

const meta: Meta = {
  title: "Composants complexes/CommandPalette",
  tags: ["stable", "v1.0.0"],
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
        { label: "Aller à : Environnements", href: "#/environments", keys: "g e" },
        { label: "Aller à : Projets", href: "#/projects", keys: "g p" },
        { label: "Nouvel atelier", href: "#/workspaces/new", keys: "n" },
        { label: "Projet : demo-site", href: "#/projects/demo-site" },
      ],
    }),
    template: `<CommandPalette v-model:open="open" :entries="entries" />`,
  }),
};
