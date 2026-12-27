import type { Meta, StoryObj } from "@storybook/vue3-vite";

import ToggleSwitch from "../../src/components/ToggleSwitch.vue";
import { fixed } from "../story";

const meta: Meta = {
  title: "Composants basiques/Switch",
  tags: ["stable", "v1.0.0"],
  parameters: fixed,
};
export default meta;

/** Off, on, then not available, with its reason. */
export const States: StoryObj = {
  render: () => ({
    components: { ToggleSwitch },
    template: `
      <p><ToggleSwitch :on="false" name="Notifications du système" /></p>
      <p><ToggleSwitch on name="Rester ouvert en arrière-plan" /></p>
      <p><ToggleSwitch :on="false" name="Icône dans la barre" unavailable aria-describedby="why" /> <span id="why">Ce bureau n’a pas de zone d’icônes.</span></p>`,
  }),
};
