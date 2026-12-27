import type { Meta, StoryObj } from "@storybook/vue3-vite";

import EmptyState from "../../src/components/EmptyState.vue";
import { fixed } from "../story";

const meta: Meta = {
  title: "Composants complexes/EmptyState",
  tags: ["experimental", "v1.0.0"],
  parameters: fixed,
};
export default meta;

/** What is missing, what it is for, and the first step. */
export const NoProject: StoryObj = {
  render: () => ({
    components: { EmptyState },
    template: `<EmptyState title="Aucun projet">
      Un projet est un dépôt GitHub. Chacune de ses branches peut avoir son atelier.
      <template #actions><button type="button" class="primary">Créer un projet</button><button type="button" class="ghost">Aide</button></template>
    </EmptyState>`,
  }),
};
