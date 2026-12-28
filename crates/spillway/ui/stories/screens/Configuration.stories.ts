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
/** Declared, with what the sandbox and the containers need. */
const declared = () => {
  const list = undeclared();
  const on = (home: string, folder: string) => {
    const program = `${home}/.local/bin/claude`;
    return {
      provider: "anthropic",
      command: [program, "-p", "--model", "{model}"],
      test: [program, "auth", "status"],
      models: {},
      quota: null,
      note: null,
      container: {
        program,
        program_found: true,
        command: ["/agent", "-p", "--model", "{model}"],
        key: "CLAUDE_CODE_OAUTH_TOKEN",
        key_file: `${folder}/keys/anthropic`,
        key_readable: true,
      },
    };
  };
  const row = { provider: "anthropic", configured: true, responds: true };
  return {
    ...list,
    described: {
      local: [on("/home/me", "/home/me/.config/spillway")],
      "dev-server-1": [on("/home/agent", "/etc/spillway")],
    },
    configuration: {
      ...list.configuration,
      providers: [{ ...row, environment: "local" }, { ...row, environment: "dev-server-1" }],
    },
  };
};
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
export const ProviderUnlimited = screen("Fournisseurs, relire un agent sans limite", "#/configuration/providers/new%2Flocal%2Fopencode-nvidia", {
  data: undeclared(),
  then: ["Relire"],
});
export const ProviderDeclared = screen("Fournisseurs, déclarés", "#/configuration/providers", { data: declared() });
export const ProviderIsolated = screen("Fournisseurs, sandbox et clé", "#/configuration/providers/edit%2Flocal%2Fanthropic", {
  data: declared(),
});
export const ProviderKey = screen("Fournisseurs, relire avec une clé", "#/configuration/providers/edit%2Flocal%2Fanthropic", {
  data: declared(),
  then: [{ field: "Clé", value: "made-up-key" }, "Relire"],
});
export const ProviderRoot = screen("Fournisseurs, environnement distant", "#/configuration/providers/edit%2Fdev-server-1%2Fanthropic", {
  data: declared(),
  then: ["Relire"],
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
