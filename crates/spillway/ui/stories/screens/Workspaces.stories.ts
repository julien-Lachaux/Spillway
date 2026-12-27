import type { Meta } from "@storybook/vue3-vite";

import { parameters, screen } from "./screen";

const meta: Meta = { id: "screens-workspaces", title: "Écrans/Ateliers", tags: ["!autodocs"], parameters };
export default meta;

export const Normal = screen("Normal", "#/workspaces");
export const Unreachable = screen("Environnement injoignable", "#/workspaces", { scenario: "unreachable" });
export const Empty = screen("Aucune donnée", "#/workspaces", { scenario: "empty" });
export const Workspace = screen("Fiche d’un atelier", "#/workspaces/local%2Fdemo-site-fix-login");
export const Logs = screen("Journaux", "#/workspaces/local%2Fdemo-site-fix-login/logs");
export const Starting = screen("Démarrage en cours", "#/workspaces/dev-server-1%2Fdemo-site-feat-search");
export const Failed = screen("Démarrage en échec", "#/workspaces/dev-server-1%2Fdemo-site-feat-export");
export const Silent = screen("Atelier d’un environnement injoignable", "#/workspaces/dev-server-2%2Fdemo-api-feat-tokens", { scenario: "unreachable" });
export const New = screen("Nouvel atelier", "#/workspaces/new");
