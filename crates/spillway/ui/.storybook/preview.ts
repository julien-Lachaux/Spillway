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

// The interface is in French.
document.documentElement.lang = "fr";

const preview: Preview = {
  tags: ["autodocs"],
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
