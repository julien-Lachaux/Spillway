import type { Meta } from "@storybook/vue3-vite";

import { parameters, screen } from "./screen";

const meta: Meta = { id: "screens-runners", title: "Écrans/Runners", tags: ["!autodocs"], parameters };
export default meta;

export const Normal = screen("Normal", "#/runners");
export const Empty = screen("Aucune donnée", "#/runners", { scenario: "empty" });
