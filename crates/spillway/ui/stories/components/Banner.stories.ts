import type { Meta, StoryObj } from "@storybook/vue3-vite";

import { fixed } from "../story";

const meta: Meta = {
  title: "Composants basiques/Banner",
  tags: ["stable", "v1.0.0"],
  parameters: fixed,
};
export default meta;

/** The ground and the border tell the state, the title says it; the text keeps its colour. */
export const States: StoryObj = {
  render: () => ({
    template: `
      <div class="banner" data-severity="danger"><p><strong>dev-1 est injoignable</strong> Vérifiez que la machine est allumée, puis actualisez.</p></div>
      <div class="banner" data-severity="warning"><p><strong>dev-2 est dans une autre version</strong> Mettez-le à jour pour agir dessus.</p></div>
      <div class="banner" data-severity="info"><p><strong>Une mise à jour est prête</strong> Elle s’installe quand aucun agent ne travaille.</p></div>
      <div class="banner" data-severity="ok"><p><strong>Le projet est prêt</strong> Vous pouvez y créer un atelier.</p></div>`,
  }),
};
