import type { Meta, StoryObj } from "@storybook/vue3-vite";

import ToastItem from "../../src/components/ToastItem.vue";
import { fixed, states } from "../story";

const meta: Meta = {
  title: "Composants complexes/Toast",
  tags: ["stable", "v1.0.0"],
  parameters: { ...fixed, ...states },
};
export default meta;

/** A success is a status, an error an alert. */
export const Kinds: StoryObj = {
  render: () => ({
    components: { ToastItem },
    template: `
      <div role="status"><ToastItem :toast="{ id: 1, kind: 'ok', message: 'Atelier demo-login supprimé.' }" /></div>
      <ToastItem :toast="{ id: 2, kind: 'error', message: 'La suppression a échoué : dev-1 ne répond pas.' }" />`,
  }),
};
