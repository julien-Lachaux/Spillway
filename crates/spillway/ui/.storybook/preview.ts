import type { Preview } from "@storybook/vue3-vite";

import "@fontsource/ibm-plex-mono/latin-400.css";
import "@fontsource/ibm-plex-mono/latin-500.css";
import "@fontsource/ibm-plex-sans/latin-400.css";
import "@fontsource/ibm-plex-sans/latin-500.css";
import "@fontsource/ibm-plex-sans/latin-600.css";
import "@fontsource/rubik/latin-600.css";
import "../src/tokens.css";
import "../src/theme.css";
import ComponentPage from "./ComponentPage.mdx";
import { theme } from "./theme";

// The interface is in French, here for what a story puts at the end of the body. The prose of a page
// of documentation is in English for Storybook: a page in French says so itself.
document.documentElement.lang = "fr";

const preview: Preview = {
  tags: ["autodocs"],
  // A screen of another colour leaves it on the root.
  beforeEach: () => {
    delete document.documentElement.dataset.accent;
  },
  decorators: [() => ({ template: `<div lang="fr" style="display: contents"><story /></div>` })],
  parameters: {
    layout: "padded",
    backgrounds: { disabled: true },
    controls: { expanded: true },
    docs: { page: ComponentPage, theme },
    // A story is a piece of a page: the landmarks and the title are the page's.
    a11y: {
      test: "error",
      config: {
        rules: ["region", "landmark-one-main", "page-has-heading-one"].map((id) => ({
          id,
          enabled: false,
        })),
      },
    },
  },
};

export default preview;
