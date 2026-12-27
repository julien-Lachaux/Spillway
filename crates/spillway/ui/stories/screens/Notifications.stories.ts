import type { Meta } from "@storybook/vue3-vite";

import { parameters, screen } from "./screen";

const meta: Meta = { id: "screens-notifications", title: "Écrans/Notifications", tags: ["!autodocs"], parameters };
export default meta;

export const Normal = screen("Normal", "#/notifications");
export const Unreachable = screen("Environnement injoignable", "#/notifications", { scenario: "unreachable" });
export const Empty = screen("Aucune donnée", "#/notifications", { scenario: "empty" });
