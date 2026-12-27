import type { Meta, StoryObj } from "@storybook/vue3-vite";

import RolePills from "../../src/components/RolePills.vue";
import StatePill from "../../src/components/StatePill.vue";
import StateSign from "../../src/components/StateSign.vue";
import StatusBadge from "../../src/components/StatusBadge.vue";
import { fixed } from "../story";

const meta: Meta = {
  title: "Composants basiques/Pill",
  tags: ["stable", "v1.1.1"],
  parameters: fixed,
};
export default meta;

/** What an environment answers. A full disc, a "!" and a bar: the shape tells the state. An
 * empty one: nothing is installed, nothing is wrong. */
export const Status: StoryObj = {
  render: () => ({
    components: { StatusBadge },
    template: `<p v-for="status in ['ok', 'incompatible', 'stale', 'unconfirmed', 'absent']" :key="status"><StatusBadge :status="status" /></p>`,
  }),
};

/** Every sign a pill can have, all of one size. */
export const Signs: StoryObj = {
  render: () => ({
    components: { StatePill },
    template: `
      <p><StatePill state="running">Démarré</StatePill></p>
      <p><StatePill state="starting">Démarrage</StatePill></p>
      <p><StatePill task="waiting">En attente</StatePill></p>
      <p><StatePill state="stopped">Arrêté</StatePill></p>
      <p><StatePill state="removing">Suppression</StatePill></p>
      <p><StatePill severity="warning">À vérifier</StatePill></p>
      <p><StatePill severity="danger">En échec</StatePill></p>`,
  }),
};

/** The sign alone, where the words are already beside it. */
export const Sign: StoryObj = {
  render: () => ({
    components: { StateSign },
    template: `<p><StateSign level="warning" /> Une limite est atteinte</p><p><StateSign level="danger" /> La lecture a échoué</p>`,
  }),
};

/** A role is a picture and a word, never a colour alone. */
export const Roles: StoryObj = {
  render: () => ({
    components: { RolePills },
    template: `<RolePills :roles="['sensei', 'dev', 'runner', 'orchestrator']" />`,
  }),
};
