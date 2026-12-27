import type { Meta, StoryObj } from "@storybook/vue3-vite";
import { ref } from "vue";

import CheckBox from "../../src/components/CheckBox.vue";
import ChoiceCard from "../../src/components/ChoiceCard.vue";
import FormField from "../../src/components/FormField.vue";
import SelectBox from "../../src/components/SelectBox.vue";
import TextInput from "../../src/components/TextInput.vue";
import { fixed, states } from "../story";

const meta: Meta = {
  title: "Composants basiques/Field",
  tags: ["stable", "v1.1.0"],
  parameters: { ...fixed, ...states },
};
export default meta;

/** The label is above and always visible, the help below. */
export const Text: StoryObj = {
  render: () => ({
    components: { FormField, TextInput },
    setup: () => ({ name: ref("demo-site"), about: ref("Une application de démonstration.") }),
    template: `<form class="form" @submit.prevent>
      <FormField id="rest" label="Nom du projet" hint="Devient le nom du dépôt GitHub." v-slot="field">
        <TextInput v-bind="field" v-model="name" />
      </FormField>
      <FormField id="focused" label="Au focus" v-slot="field">
        <TextInput v-bind="field" v-model="name" class="is-focused" />
      </FormField>
      <FormField id="long" label="Description" v-slot="field">
        <TextInput v-bind="field" v-model="about" multiline rows="3" />
      </FormField>
    </form>`,
  }),
};

/** An error is written under the field and linked to it. */
export const Invalid: StoryObj = {
  render: () => ({
    components: { FormField, TextInput },
    setup: () => ({ name: ref("Mon serveur") }),
    template: `<form class="form" @submit.prevent>
      <FormField id="invalid" label="Nom de l’environnement" error="Lettres minuscules, chiffres et tirets seulement." v-slot="field">
        <TextInput v-bind="field" v-model="name" />
      </FormField>
    </form>`,
  }),
};

/** A drop-down opens over its field. */
export const Select: StoryObj = {
  render: () => ({
    components: { FormField, SelectBox },
    setup: () => ({
      chosen: ref("dev-1"),
      options: [
        { value: "local", label: "Poste local" },
        { value: "dev-1", label: "dev-1" },
        { value: "dev-2", label: "dev-2 (injoignable)", disabled: true },
      ],
    }),
    template: `<div class="form"><FormField id="environment" label="Environnement" v-slot="field">
      <SelectBox v-bind="field" v-model="chosen" :options="options" />
    </FormField></div>`,
  }),
};

export const Check: StoryObj = {
  render: () => ({
    components: { CheckBox },
    setup: () => ({ ends: ref(true), runs: ref(false) }),
    template: `<form class="form" @submit.prevent>
      <CheckBox v-model="ends">Notifier la fin d’une tâche</CheckBox>
      <CheckBox v-model="runs">Notifier chaque run</CheckBox>
    </form>`,
  }),
};

/** One of a few choices, each with what it means. */
export const Choices: StoryObj = {
  render: () => ({
    components: { ChoiceCard },
    setup: () => ({ chosen: ref("private") }),
    template: `<form class="form" @submit.prevent>
      <fieldset class="choices">
        <legend>Visibilité</legend>
        <ChoiceCard v-model="chosen" name="visibility" value="private"><strong>Privé</strong> <span class="detail">Vous choisissez qui y a accès.</span></ChoiceCard>
        <ChoiceCard v-model="chosen" name="visibility" value="public"><strong>Public</strong> <span class="detail">Tout le monde peut le lire.</span></ChoiceCard>
        <ChoiceCard v-model="chosen" name="visibility" value="internal" disabled><strong>Interne</strong> <span class="detail">Réservé aux organisations.</span></ChoiceCard>
      </fieldset>
    </form>`,
  }),
};
