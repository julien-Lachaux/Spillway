import type { Meta } from "@storybook/vue3-vite";

import { parameters, screen } from "./screen";

const meta: Meta = { id: "screens-welcome", title: "Écrans/Premier lancement", tags: ["!autodocs"], parameters };
export default meta;

export const First = screen("Premier lancement", "#/overview", { scenario: "first" });
