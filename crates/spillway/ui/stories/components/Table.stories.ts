import type { Meta, StoryObj } from "@storybook/vue3-vite";

import BaseButton from "../../src/components/BaseButton.vue";
import DataTable from "../../src/components/DataTable.vue";
import RowMenu from "../../src/components/RowMenu.vue";
import StatePill from "../../src/components/StatePill.vue";
import { fixed } from "../story";

const meta: Meta = {
  title: "Composants complexes/Table",
  tags: ["stable", "v1.1.0"],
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
    components: { BaseButton, DataTable, RowMenu, StatePill },
    setup: () => ({ rows, columns: ["Atelier", "État", { name: "Actions", hidden: true }] }),
    template: `<DataTable caption="Ateliers de dev-1" :columns="columns">
      <tr v-for="row in rows" :key="row.name">
        <th scope="row"><span class="mono">{{ row.name }}</span><span class="detail">{{ row.project }}</span></th>
        <td><StatePill :state="row.state">{{ row.words }}</StatePill></td>
        <td class="row-actions"><div class="row-buttons">
          <BaseButton :aria-label="'Ouvrir ' + row.name">Ouvrir</BaseButton>
          <RowMenu :label="'Autres actions sur ' + row.name"><BaseButton>Redémarrer</BaseButton><BaseButton look="danger">Supprimer</BaseButton></RowMenu>
        </div></td>
      </tr>
    </DataTable>`,
  }),
};
