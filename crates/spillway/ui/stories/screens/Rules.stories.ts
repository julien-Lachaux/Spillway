import type { Meta } from "@storybook/vue3-vite";

import { parameters, screen } from "./screen";

const meta: Meta = { id: "screens-rules", title: "Écrans/Règles", tags: ["!autodocs"], parameters };
export default meta;

export const Normal = screen("Normal", "#/rules/demo-site");
export const Inactive = screen("Agent inactif", "#/rules/demo-api");
export const Empty = screen("Aucune donnée", "#/rules", { scenario: "empty" });
