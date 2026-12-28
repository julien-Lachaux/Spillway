import type { Meta } from "@storybook/vue3-vite";

import { parameters, screen } from "./screen";

const meta: Meta = { id: "screens-documentation", title: "Écrans/Documentation", tags: ["!autodocs"], parameters };
export default meta;

export const Guide = screen("Guide", "#/docs");
export const Help = screen("Aide d’un écran", "#/workspaces/local%2Fdemo-site-fix-login", { then: [/^Aide/] });
