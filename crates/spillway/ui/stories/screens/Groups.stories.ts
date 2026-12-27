import type { Meta } from "@storybook/vue3-vite";

import { parameters, screen } from "./screen";

const meta: Meta = { id: "screens-groups", title: "Écrans/Groupes", tags: ["!autodocs"], parameters };
export default meta;

export const Normal = screen("Normal", "#/groups");
export const Empty = screen("Aucune donnée", "#/groups", { scenario: "empty" });
export const Group = screen("Fiche d’un groupe", "#/groups/tools");
export const Different = screen("Groupe différent selon l’environnement", "#/groups/site");
export const New = screen("Nouveau groupe", "#/new-group");
