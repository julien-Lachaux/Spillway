import type { Meta, StoryObj } from "@storybook/vue3-vite";

import ActionButton from "../../src/components/ActionButton.vue";
import BaseButton from "../../src/components/BaseButton.vue";
import { fixed, states } from "../story";

const meta: Meta = { title: "Composants basiques/Button", tags: ["stable", "v1.2.0"] };
export default meta;

/** A row of one variant: at rest, hovered, focused, not available. */
const row = (look: string, label: string, inside = label) => `
  <tr>
    <th scope="row">${look || "plain"}</th>
    <td v-for="state in ['', 'is-hovered', 'is-focused']" :key="state">
      <BaseButton look="${look}" :class="state" ${inside === label ? "" : `name="${label}"`}>${inside}</BaseButton>
    </td>
    <td><BaseButton look="${look}" unavailable ${inside === label ? "" : `name="${label}"`}>${inside}</BaseButton></td>
  </tr>`;
const cross =
  '<svg class="icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path d="M5 5l14 14M19 5L5 19" /></svg>';

/** Each variant, in each state. A coloured button lights up in its own colour. */
export const Variants: StoryObj = {
  parameters: { ...fixed, ...states },
  render: () => ({
    components: { BaseButton },
    template: `<table>
      <caption class="visually-hidden">Variantes du bouton</caption>
      <thead><tr><th scope="col">Variante</th><th scope="col">Repos</th><th scope="col">Survol</th><th scope="col">Focus</th><th scope="col">Indisponible</th></tr></thead>
      <tbody>
        ${row("", "Nouvelle tâche")}
        ${row("primary", "Nouvel atelier")}
        ${row("danger", "Supprimer")}
        ${row("ghost", "Actualiser")}
        ${row("picture", "Fermer", cross)}
      </tbody>
    </table>`,
  }),
};

interface ActionArgs {
  label: string;
  tone?: "primary" | "danger";
  hold: boolean;
  blocked?: string;
}

const action = (args: ActionArgs) => ({
  components: { ActionButton },
  setup: () => ({ args, action: () => Promise.resolve() }),
  template: `<ActionButton v-bind="args" done="Fait" :action="action" />`,
});

/** The button of an action: it says that it runs, then what went wrong. */
export const Action: StoryObj<ActionArgs> = {
  args: { label: "Redémarrer", hold: false },
  argTypes: { tone: { control: "inline-radio", options: [undefined, "primary", "danger"] } },
  render: action,
};

/** An action that is not offered keeps the focus and says why. */
export const Blocked: StoryObj<ActionArgs> = {
  args: { label: "Redémarrer", hold: false, blocked: "L’environnement ne répond pas." },
  render: action,
};

/** A deletion: a long press, then a question. */
export const Deletion: StoryObj = {
  parameters: fixed,
  render: () => ({
    components: { ActionButton },
    setup: () => ({
      action: () => Promise.resolve(),
      confirm: {
        title: "Supprimer l’atelier demo-login ?",
        detail: "Sa base de données est effacée. La branche reste.",
      },
    }),
    template: `<ActionButton label="Supprimer" done="Supprimé" hold :action="action" :confirm="confirm" />`,
  }),
};
