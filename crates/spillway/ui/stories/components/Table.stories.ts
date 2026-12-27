import type { Meta, StoryObj } from "@storybook/vue3-vite";

import RowMenu from "../../src/components/RowMenu.vue";
import { fixed } from "../story";

const meta: Meta = {
  title: "Composants complexes/Table",
  tags: ["stable", "v1.0.0"],
  parameters: fixed,
};
export default meta;

const rows = [
  { name: "feature/login", project: "demo-site", state: "running", words: "Démarré" },
  { name: "fix/menu", project: "demo-site", state: "stopped", words: "Arrêté" },
  { name: "feature/export", project: "demo-api", state: "failed", words: "En échec" },
];

/** The frame scrolls when short of room: the keyboard then reaches it. */
export const Table: StoryObj = {
  render: () => ({
    components: { RowMenu },
    setup: () => ({ rows }),
    template: `<div class="scroll" role="region" tabindex="0" aria-label="Ateliers">
      <table>
        <caption class="visually-hidden">Ateliers de dev-1</caption>
        <thead><tr><th scope="col">Atelier</th><th scope="col">État</th><th scope="col"><span class="visually-hidden">Actions</span></th></tr></thead>
        <tbody>
          <tr v-for="row in rows" :key="row.name">
            <th scope="row"><span class="mono">{{ row.name }}</span><span class="detail">{{ row.project }}</span></th>
            <td><span class="badge" :data-state="row.state">{{ row.words }}</span></td>
            <td class="row-actions"><div class="row-buttons">
              <button type="button" :aria-label="'Ouvrir ' + row.name">Ouvrir</button>
              <RowMenu :label="'Autres actions sur ' + row.name"><button type="button">Redémarrer</button><button type="button" class="danger">Supprimer</button></RowMenu>
            </div></td>
          </tr>
        </tbody>
      </table></div>`,
  }),
};
