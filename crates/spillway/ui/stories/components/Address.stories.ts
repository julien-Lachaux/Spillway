import type { Meta, StoryObj } from "@storybook/vue3-vite";

import AddressLink from "../../src/components/AddressLink.vue";
import ReadyAddress from "../../src/components/ReadyAddress.vue";
import { fixed } from "../story";

const meta: Meta = {
  title: "Composants complexes/Address",
  tags: ["stable", "v1.0.0"],
  parameters: fixed,
};
export default meta;

/** In a line, shortened in a table, and one that is not a web address: it does not open. */
export const Lines: StoryObj = {
  render: () => ({
    components: { AddressLink },
    template: `<p><AddressLink url="https://demo-site-fix-login.dev.example.com" /></p>
      <p><AddressLink url="https://demo-site-fix-login-with-a-long-name.dev.example.com" short no-copy /></p>
      <p><AddressLink url="ftp://files.example.com" /></p>`,
  }),
};

/** What was just started. */
export const Ready: StoryObj = {
  render: () => ({
    components: { ReadyAddress },
    template: `<ReadyAddress title="Déploiement terminé." url="https://demo-site.dev.example.com">Le premier atelier tourne.
      <template #more><a class="btn ghost" href="#projets">Voir les projets</a></template></ReadyAddress>`,
  }),
};
