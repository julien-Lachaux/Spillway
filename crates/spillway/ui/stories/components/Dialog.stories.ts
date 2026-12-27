import type { Meta, StoryObj } from "@storybook/vue3-vite";
import { screen, userEvent } from "storybook/test";

import ActionButton from "../../src/components/ActionButton.vue";
import FormDialog from "../../src/components/FormDialog.vue";
import { fixed, framed } from "../story";

const meta: Meta = {
  title: "Composants complexes/Dialog",
  tags: ["stable", "v1.0.1"],
  parameters: { ...fixed, ...framed(420) },
};
export default meta;

/** A short input, over the list it adds to. */
export const Form: StoryObj = {
  render: () => ({
    components: { FormDialog },
    template: `<FormDialog title="Créer un groupe">
      <form class="form" @submit.prevent><label for="group">Nom du groupe</label><input id="group" type="text" value="demo" /></form>
    </FormDialog>`,
  }),
};

/** A question before what cannot be undone: what goes with it, and what to do first. */
export const Confirmation: StoryObj = {
  render: () => ({
    components: { ActionButton },
    setup: () => ({
      action: () => Promise.resolve(),
      confirm: {
        title: "Retirer l’environnement dev-1 ?",
        detail: "Spillway ne le lira plus.",
        list: { heading: "Restent sur la machine", items: ["2 ateliers", "1 projet"] },
        warning: {
          title: "Un agent y travaille",
          detail: "Attendez la fin de sa tâche.",
          href: "#taches",
          link: "Voir la tâche",
        },
        tone: "danger",
      },
    }),
    template: `<ActionButton label="Retirer" done="Retiré" :action="action" :confirm="confirm" />`,
  }),
  play: async () => {
    await userEvent.click(await screen.findByRole("button", { name: "Retirer" }));
    await screen.findByRole("alertdialog");
  },
};
