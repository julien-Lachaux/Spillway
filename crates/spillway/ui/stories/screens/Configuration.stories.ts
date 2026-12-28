import type { Meta } from "@storybook/vue3-vite";

import { only } from "./scenarios";
import { parameters, screen } from "./screen";

const meta: Meta = { id: "screens-configuration", title: "Écrans/Configuration", tags: ["!autodocs"], parameters };
export default meta;

export const General = screen("Vue d’ensemble", "#/configuration");
export const Providers = screen("Fournisseurs et modèles", "#/configuration/providers");
const model = (level: number, id: string, access: "free" | "subscription", private_code: boolean) => ({
  level,
  lane: "agent" as const,
  id,
  provider: id.split("/")[0]!,
  access,
  validation: level === 5,
  private_code,
});
const matrix = {
  levels: ["trivial", "standard", "complex", "hard", "critical"].map((meaning, i) => ({ number: i + 1, meaning })),
  models: [
    model(1, "google/example-lite@20260101", "free", false),
    model(2, "nvidia/example-flash@20260101", "free", false),
    model(3, "nvidia/example-ultra@20260101", "free", false),
    model(4, "anthropic/example-large@20260101", "subscription", true),
    model(5, "anthropic/example-top@20260101", "subscription", true),
  ],
  public_projects: [],
  level_5_projects: [],
  level_5_agents: [],
  problem: null,
};
/** Installed everywhere, and declared nowhere yet: what the first visit shows. */
const undeclared = () => ({
  matrix,
  installed: Object.fromEntries(
    [["local", "/home/me"], ["dev-server-1", "/home/agent"]].map(([environment, home]) => [
      environment,
      [{ name: "~/.local/bin/claude", path: `${home}/.local/bin/claude` }],
    ]),
  ),
  configuration: { ...only(["local", "dev-server-1"]).configuration!, providers: [] },
});
const isolated = "Autoriser aussi les modes sandbox et conteneur";
export const ProvidersNone = screen("Fournisseurs, aucun déclaré", "#/configuration/providers", { data: undeclared() });
export const ProviderNew = screen("Fournisseurs, ajouter", "#/configuration/providers/new", { data: undeclared() });
export const ProviderNames = screen("Fournisseurs, noms des modèles", "#/configuration/providers/new%2Flocal%2Fopencode-nvidia", {
  data: undeclared(),
  at: /^Modèles de la matrice/,
});
export const ProviderReview = screen("Fournisseurs, relire", "#/configuration/providers/new", {
  data: undeclared(),
  then: ["Relire"],
});
export const ProviderIsolated = screen("Fournisseurs, sandbox et clé", "#/configuration/providers/new", {
  data: undeclared(),
  then: [{ box: isolated }, { field: "Clé", value: "made-up-key" }, "Relire"],
});
export const ProviderRoot = screen("Fournisseurs, environnement distant", "#/configuration/providers/new%2Fdev-server-1%2Fclaude-code", {
  data: undeclared(),
  then: [{ box: isolated }, "Relire"],
});
export const Defaults = screen("Orchestrateur", "#/configuration/orchestrator");
export const Approvals = screen("Validations", "#/configuration/approvals");
export const Versions = screen("Versions", "#/configuration/versions");
export const Limits = screen("Limites", "#/configuration/limits");
export const Alerts = screen("Alertes", "#/configuration/alerts");
export const News = screen("Notifications", "#/configuration/notifications");
export const Display = screen("Affichage", "#/configuration/display");
export const DisplayYellow = screen("Affichage, en jaune", "#/configuration/display", { accent: "yellow" });
export const Shortcuts = screen("Raccourcis", "#/configuration/shortcuts");
