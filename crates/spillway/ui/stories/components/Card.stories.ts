import type { Meta, StoryObj } from "@storybook/vue3-vite";

import BaseCard from "../../src/components/BaseCard.vue";
import KpiTile from "../../src/components/KpiTile.vue";
import StatePill from "../../src/components/StatePill.vue";
import { fixed, states } from "../story";

const meta: Meta = {
  title: "Composants basiques/Card",
  tags: ["stable", "v1.1.0"],
  parameters: { ...fixed, ...states },
};
export default meta;

export const Card: StoryObj = {
  render: () => ({
    components: { BaseCard, StatePill },
    template: `<BaseCard aria-labelledby="card-title">
      <div class="card-head"><h2 id="card-title">dev-1</h2><StatePill status="ok">Joignable</StatePill></div>
      <p>Deux ateliers démarrés, aucun run en cours.</p>
    </BaseCard>`,
  }),
};

/** A tile that leads somewhere is clickable as a whole: it lights up like a button. */
export const Tiles: StoryObj = {
  parameters: {
    pseudo: { hover: [".is-hovered a"], focusVisible: [".is-focused a"], focus: [".is-focused a"] },
  },
  render: () => ({
    components: { KpiTile },
    template: `<ul class="tiles kpis">
      <KpiTile label="Ateliers" href="#ateliers"><template #figure>4 <small>/ 8</small></template><span class="detail">sur deux environnements</span></KpiTile>
      <KpiTile label="Runs" href="#runs" class="is-hovered"><template #figure>2</template><span class="detail">survolée</span></KpiTile>
      <KpiTile label="Tâches" href="#taches" class="is-focused"><template #figure>7</template><span class="detail">au focus</span></KpiTile>
    </ul>`,
  }),
};
