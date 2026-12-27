import type { StorybookConfig } from "@storybook/vue3-vite";

const config: StorybookConfig = {
  framework: "@storybook/vue3-vite",
  stories: ["../stories/**/*.mdx", "../stories/**/*.stories.ts"],
  addons: ["@storybook/addon-docs", "@storybook/addon-a11y", "storybook-addon-pseudo-states"],
  // What Storybook opens on comes first.
  storySorts: [
    {
      order: [
        "Charte graphique",
        ["Introduction", "Logo", "Couleurs", "Typographie"],
        "Brand guide",
        ["Introduction", "Logo", "Colours", "Typography"],
        "Composants basiques",
        "Composants complexes",
        "Écrans",
        ["Premier lancement", "Aperçu", "Environnements", "Groupes", "Projets", "Projet guidé", "Compte GitHub", "Ateliers"],
      ],
    },
  ],
  // Nothing about its use leaves the machine, and it asks nothing of the network.
  core: { disableTelemetry: true, disableWhatsNewNotifications: true },
};

export default config;
