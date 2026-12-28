import type { Meta } from "@storybook/vue3-vite";

import { withOrchestrator } from "./scenarios";
import { parameters, screen } from "./screen";

const meta: Meta = { id: "screens-orchestrator", title: "Écrans/Orchestrateur", tags: ["!autodocs"], parameters };
export default meta;

export const Tasks = screen("Tâches", "#/orchestrator");
export const Unreachable = screen("Environnement injoignable", "#/orchestrator", { scenario: "unreachable" });
export const Empty = screen("Aucune donnée", "#/orchestrator", { scenario: "empty" });
export const Off = screen("Orchestrateur du poste arrêté", "#/orchestrator", {
  data: withOrchestrator({ state: "stopped", since: null, own: false }),
});
export const Elsewhere = screen("Orchestrateur démarré hors de Spillway", "#/orchestrator/processes", {
  data: withOrchestrator({ own: false }),
});
export const Stopping = screen("Arrêter l'orchestrateur du poste", "#/orchestrator", {
  then: ["Arrêter l'orchestrateur de ce poste"],
});
export const Quitting = screen("Quitter pendant qu'un agent travaille", "#/orchestrator", {
  working: ["Handle empty cart totals"],
  then: ["Fermer la fenêtre"],
});
export const Projects = screen("Projets", "#/orchestrator/projects");
export const Processes = screen("Processus", "#/orchestrator/processes");
export const Running = screen("Tâche en cours", "#/tasks/local%2Ft-1");
export const Failed = screen("Tâche en échec", "#/tasks/local%2Ft-2");
export const Review = screen("Tâche à relire", "#/tasks/local%2Ft-3");
export const Approval = screen("Tâche à valider", "#/tasks/local%2Ft-4");
export const Publish = screen("Tâche à publier", "#/tasks/local%2Ft-6");
export const Publishing = screen("Publier une tâche", "#/tasks/local%2Ft-6", { then: ["Publier…"] });
export const Published = screen("Pull request ouverte", "#/tasks/local%2Ft-6", {
  then: ["Publier…", { field: "Titre de la pull request", value: "Empty cart" }, "Publier"],
});
export const Stopped = screen("Publication arrêtée", "#/tasks/local%2Ft-6", {
  then: ["Publier…", { field: "Titre de la pull request", value: "moved" }, "Publier"],
});
export const New = screen("Nouvelle tâche", "#/tasks/new");
export const NotReady = screen("Nouvelle tâche, rien n'est prêt", "#/tasks/new", { data: withOrchestrator(null) });
export const NotGiven = screen("Nouvelle tâche, projet à confier", "#/tasks/new", { data: withOrchestrator({ projects: [] }) });
