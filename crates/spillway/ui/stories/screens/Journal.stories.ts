import type { Meta } from "@storybook/vue3-vite";

import { parameters, screen } from "./screen";

const meta: Meta = { id: "screens-journal", title: "Écrans/Journal", tags: ["!autodocs"], parameters };
export default meta;

export const Normal = screen("Normal", "#/journal");
export const Unreachable = screen("Environnement injoignable", "#/journal", { scenario: "unreachable" });
export const Empty = screen("Aucune donnée", "#/journal", { scenario: "empty" });
