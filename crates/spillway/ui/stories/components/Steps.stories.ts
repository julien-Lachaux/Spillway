import type { Meta, StoryObj } from "@storybook/vue3-vite";

import GuidedStep, { type GuidedState } from "../../src/components/GuidedStep.vue";
import GuidedSteps from "../../src/components/GuidedSteps.vue";
import StartSteps from "../../src/components/StartSteps.vue";
import { fakeClient } from "../../src/data/client";
import type { Workspace } from "../../src/data/types";
import { fixed, framed } from "../story";

const meta: Meta = {
  title: "Composants complexes/Steps",
  tags: ["stable", "v1.0.3"],
  parameters: fixed,
};
export default meta;

const workspace: Workspace = {
  slug: "feature-login",
  project: "demo-site",
  branch: "feature/login",
  worktree: "/srv/demo-site/feature-login",
  url: "https://feature-login.dev.example.com",
  state: "starting",
  step: "containers",
  error: null,
  containers: { running: 1, total: 2 },
  warnings: [],
  created_at: "2026-01-15T09:12:00Z",
  created_by: "operator",
};

/** The progress of what runs by itself. */
export const Progress: StoryObj = {
  render: () => ({
    components: { StartSteps },
    setup: () => ({ workspace }),
    template: `<StartSteps :workspace="workspace" has-up />`,
  }),
};

/** The step that failed is told by its sign and in words. */
export const Failed: StoryObj = {
  render: () => ({
    components: { StartSteps },
    setup: () => ({ workspace: { ...workspace, state: "failed" } }),
    template: `<StartSteps :workspace="workspace" has-up />`,
  }),
};

const guided = (state: GuidedState, status?: string) => () => ({
  components: { GuidedStep, GuidedSteps },
  setup: () => ({
    client: fakeClient(),
    state,
    status,
    steps: [
      { id: "app", label: "Créer l’application", state: "checked" },
      { id: "key", label: "Ajouter la clé", state: "current" },
      { id: "end", label: "Vérifier", state: "todo" },
    ],
  }),
  template: `<GuidedSteps name="Préparer le dépôt" subject="example/demo-site" :steps="steps" :client="client" topic="guide/repository#add-the-deploy-key" v-slot="{ position }">
    <GuidedStep title="Ajouter la clé de déploiement" :position="position" say="GitHub doit connaître la clé de cet environnement."
      :copies="[{ label: 'Titre', value: 'dev-1' }]" :todo="['Collez le titre et la clé.', 'Cliquez sur **Add key**.']"
      action="Ouvrir GitHub" external :state="state" :status="status" previous />
  </GuidedSteps>`,
});

/** What is done by hand elsewhere, one step at a time over the whole window. */
export const Guided: StoryObj = { parameters: framed(560), render: guided("idle") };

export const GuidedFailure: StoryObj = {
  parameters: framed(560),
  render: guided("failed", "La clé n’est pas encore sur le dépôt."),
};
