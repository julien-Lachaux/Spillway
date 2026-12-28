import type { Meta } from "@storybook/vue3-vite";

import { parameters, screen } from "./screen";

const meta: Meta = { id: "screens-overview", title: "Écrans/Aperçu", tags: ["!autodocs"], parameters };
export default meta;

export const Normal = screen("Normal", "#/overview");
export const Waiting = screen("À traiter", "#/overview", { at: /^À traiter/ });
export const Unreachable = screen("Environnement injoignable", "#/overview", { scenario: "unreachable" });
export const Incompatible = screen("Version incompatible", "#/overview", { scenario: "incompatible" });
export const Empty = screen("Aucune donnée", "#/overview", { scenario: "empty" });
export const Search = screen("Recherche", "#/overview", { then: [/^Chercher ou agir/] });
export const Hidden = screen("Menu masqué", "#/overview", { then: [/^Masquer le menu/] });

/** What a window of 1280×800 shows at 200 %: its bar stays at the top, over the menu. */
export const Zoomed = { ...screen("Fenêtre très agrandie", "#/overview"), tags: ["zoomed-window"] };
export const ZoomedDialog = { ...screen("Fenêtre très agrandie, dialogue", "#/new-group"), tags: ["zoomed-window"] };
