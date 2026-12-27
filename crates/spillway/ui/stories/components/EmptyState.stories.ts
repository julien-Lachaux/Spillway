import type { Meta, StoryObj } from "@storybook/vue3-vite";

import BaseButton from "../../src/components/BaseButton.vue";
import EmptyState from "../../src/components/EmptyState.vue";
import { fixed } from "../story";

const meta: Meta = {
  title: "Composants complexes/EmptyState",
  tags: ["stable", "v1.1.0"],
  parameters: fixed,
};
export default meta;

/** What is missing, what it is for, and the first step. */
export const NoProject: StoryObj = {
  render: () => ({
    components: { BaseButton, EmptyState },
    template: `<EmptyState title="Aucun projet">
      Un projet est un dépôt GitHub. Chacune de ses branches peut avoir son atelier.
      <template #actions><BaseButton look="primary">Créer un projet</BaseButton><BaseButton look="ghost">Aide</BaseButton></template>
    </EmptyState>`,
  }),
};
