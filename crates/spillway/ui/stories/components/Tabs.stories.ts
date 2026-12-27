import type { Meta, StoryObj } from "@storybook/vue3-vite";
import { TabsContent, TabsList, TabsRoot, TabsTrigger } from "reka-ui";

import { fixed, states } from "../story";

const meta: Meta = {
  title: "Composants basiques/Tabs",
  tags: ["stable", "v1.0.0"],
  parameters: { ...fixed, ...states },
};
export default meta;

/** The arrows go from one tab to the next. */
export const Tabs: StoryObj = {
  render: () => ({
    components: { TabsContent, TabsList, TabsRoot, TabsTrigger },
    template: `<TabsRoot default-value="workspaces">
      <TabsList class="tabs" aria-label="Contenu de dev-1">
        <TabsTrigger value="workspaces">Ateliers<span class="tab-count" aria-hidden="true">4</span></TabsTrigger>
        <TabsTrigger value="runs" class="is-hovered">Runs</TabsTrigger>
        <TabsTrigger value="measures">Mesures</TabsTrigger>
      </TabsList>
      <TabsContent value="workspaces"><p>Quatre ateliers.</p></TabsContent>
      <TabsContent value="runs"><p>Aucun run.</p></TabsContent>
      <TabsContent value="measures"><p>Aucune mesure.</p></TabsContent>
    </TabsRoot>`,
  }),
};
