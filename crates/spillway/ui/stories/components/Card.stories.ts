import type { Meta, StoryObj } from "@storybook/vue3-vite";

import { fixed, states } from "../story";

const meta: Meta = {
  title: "Composants basiques/Card",
  tags: ["stable", "v1.0.0"],
  parameters: { ...fixed, ...states },
};
export default meta;

export const Card: StoryObj = {
  render: () => ({
    template: `<section class="card" aria-labelledby="card-title">
      <div class="card-head"><h2 id="card-title">dev-1</h2><span class="badge" data-status="ok">Joignable</span></div>
      <p>Deux ateliers démarrés, aucun run en cours.</p>
    </section>`,
  }),
};

/** A tile is clickable as a whole: it lights up like a button. */
export const Tiles: StoryObj = {
  render: () => ({
    template: `<ul class="tiles kpis">
      <li class="tile"><a class="detail" href="#ateliers">Ateliers</a><span class="tile-value">4 <small>/ 8</small></span><span class="detail">sur deux environnements</span></li>
      <li class="tile"><a class="detail is-hovered" href="#runs">Runs</a><span class="tile-value">2</span><span class="detail">survolée</span></li>
      <li class="tile"><a class="detail is-focused" href="#taches">Tâches</a><span class="tile-value">7</span><span class="detail">au focus</span></li>
    </ul>`,
  }),
};
