import type { Meta } from "@storybook/vue3-vite";

import { parameters, screen } from "./screen";

const meta: Meta = { id: "screens-configuration", title: "Écrans/Configuration", tags: ["!autodocs"], parameters };
export default meta;

export const General = screen("Vue d’ensemble", "#/configuration");
export const Providers = screen("Fournisseurs et modèles", "#/configuration/providers");
export const Defaults = screen("Orchestrateur", "#/configuration/orchestrator");
export const Approvals = screen("Validations", "#/configuration/approvals");
export const Versions = screen("Versions", "#/configuration/versions");
export const Limits = screen("Limites", "#/configuration/limits");
export const Alerts = screen("Alertes", "#/configuration/alerts");
export const News = screen("Notifications", "#/configuration/notifications");
export const Display = screen("Affichage", "#/configuration/display");
export const DisplayYellow = screen("Affichage, en jaune", "#/configuration/display", { accent: "yellow" });
export const Shortcuts = screen("Raccourcis", "#/configuration/shortcuts");
