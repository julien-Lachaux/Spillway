import type { Meta } from "@storybook/vue3-vite";

import { only, withOrchestrator } from "./scenarios";
import { parameters, screen } from "./screen";

const meta: Meta = { id: "screens-projects", title: "Écrans/Projets", tags: ["!autodocs"], parameters };
export default meta;

export const Normal = screen("Normal", "#/projects");
export const Unreachable = screen("Environnement injoignable", "#/projects", { scenario: "unreachable" });
export const Empty = screen("Aucune donnée", "#/projects", { scenario: "empty" });
export const Project = screen("Fiche d’un projet", "#/projects/demo-site");
export const NotReady = screen("Fiche d’un projet pas encore prêt", "#/projects/demo-site", { data: withOrchestrator(null) });
export const Rule = screen("Détail d’une règle GitHub", "#/projects/demo-site", { then: ["Voir le détail de la règle Required reviews"] });
export const Reviews = screen("Revues exigées", "#/projects/demo-site", { then: ["Choisir les jobs des deux revues"] });
export const Settings = screen("Réglages du dépôt, étape guidée", "#/projects/demo-site", { then: ["Terminer les réglages"] });
export const Agents = screen("Agents : la section", "#/projects/demo-site", { at: /^Agents$/ });
export const AgentsOff = screen("Agents : désactiver, avec les conséquences", "#/projects/demo-site", {
  then: ["Choisir les agents actifs", "Testeur front", "Relecteur sécurité"],
});
export const AgentsText = screen("Agents : personnaliser", "#/projects/demo-site", { then: ["Personnaliser : Développeur front"] });
export const AgentsOrigin = screen("Agents : revenir au texte d’origine", "#/projects/demo-site", {
  then: ["Personnaliser : Développeur front", "Revenir au texte d'origine"],
});
export const AgentsPending = screen("Agents : pull requests en attente", "#/projects/demo-site", {
  then: ["Personnaliser : Développeur front", "Revenir au texte d'origine", "Ouvrir la pull request", "Choisir les agents actifs", "Relecteur de version", "Ouvrir la pull request"],
  at: /^Agents$/,
});
export const Commands = screen("Commandes à approuver", "#/approvals");
export const New = screen("Créer un projet", "#/new-project");
/** The workstation alone runs the tests itself. */
export const WithoutRunner = screen("Projet sur un poste sans runner", "#/projects/demo-site", { data: { ...only(["local"]), orchestrators: [] } });
