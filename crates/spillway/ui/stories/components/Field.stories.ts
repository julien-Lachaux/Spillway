import type { Meta, StoryObj } from "@storybook/vue3-vite";
import { ref } from "vue";

import SelectBox from "../../src/components/SelectBox.vue";
import { fixed, states } from "../story";

const meta: Meta = {
  title: "Composants basiques/Field",
  tags: ["stable", "v1.0.0"],
  parameters: { ...fixed, ...states },
};
export default meta;

/** The label is above and always visible, the help below. */
export const Text: StoryObj = {
  render: () => ({
    template: `<form class="form" @submit.prevent>
      <label for="rest">Nom du projet</label>
      <input id="rest" type="text" value="demo-site" aria-describedby="rest-help" />
      <p id="rest-help" class="detail">Devient le nom du dépôt GitHub.</p>
      <label for="focused">Au focus</label>
      <input id="focused" class="is-focused" type="text" value="demo-site" />
      <label for="long">Description</label>
      <textarea id="long" rows="3">Une application de démonstration.</textarea>
    </form>`,
  }),
};

/** An error is written under the field and linked to it. */
export const Invalid: StoryObj = {
  render: () => ({
    template: `<form class="form" @submit.prevent>
      <label for="invalid">Nom de l’environnement</label>
      <input id="invalid" type="text" value="Mon serveur" aria-invalid="true" aria-describedby="invalid-why" />
      <p id="invalid-why" class="detail error">Lettres minuscules, chiffres et tirets seulement.</p>
    </form>`,
  }),
};

/** A drop-down opens over its field. */
export const Select: StoryObj = {
  render: () => ({
    components: { SelectBox },
    setup: () => ({
      chosen: ref("dev-1"),
      options: [
        { value: "local", label: "Poste local" },
        { value: "dev-1", label: "dev-1" },
        { value: "dev-2", label: "dev-2 (injoignable)", disabled: true },
      ],
    }),
    template: `<div class="form"><label for="environment">Environnement</label>
      <SelectBox id="environment" v-model="chosen" :options="options" /></div>`,
  }),
};

export const Check: StoryObj = {
  render: () => ({
    template: `<form class="form" @submit.prevent>
      <label class="check"><input type="checkbox" checked /> Notifier la fin d’une tâche</label>
      <label class="check"><input type="checkbox" /> Notifier chaque run</label>
    </form>`,
  }),
};
