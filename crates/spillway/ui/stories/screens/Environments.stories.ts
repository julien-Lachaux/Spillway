import type { Meta } from "@storybook/vue3-vite";

import { withoutLocal } from "./scenarios";
import { parameters, screen } from "./screen";

const meta: Meta = { id: "screens-environments", title: "Écrans/Environnements", tags: ["!autodocs"], parameters };
export default meta;

export const Normal = screen("Normal", "#/environments");
/** At 800×600: the columns that repeat another one leave their room to the actions. */
export const SmallWindow = { ...screen("Petite fenêtre", "#/environments"), tags: ["small-window"] };
export const Unreachable = screen("Environnement injoignable", "#/environments", { scenario: "unreachable" });
export const Incompatible = screen("Version incompatible", "#/environments", { scenario: "incompatible" });
export const Workstation = screen("Fiche du poste", "#/environments/local");
/** On Windows, or before `spillway-env` is installed: nothing is wrong. */
export const NotInstalled = screen("Poste sans spillway-env", "#/environments", { data: withoutLocal() });
export const WorkstationNotInstalled = screen("Fiche du poste sans spillway-env", "#/environments/local", { data: withoutLocal() });
export const Server = screen("Fiche d’un serveur", "#/environments/dev-server-1");
export const SilentServer = screen("Fiche d’un serveur injoignable", "#/environments/dev-server-2", { scenario: "unreachable" });
export const OtherVersion = screen("Fiche d’un serveur incompatible", "#/environments/dev-server-3", { scenario: "incompatible" });
export const Add = screen("Ajouter un environnement", "#/add-environment");
