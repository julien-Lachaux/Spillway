// Every text of the interface, in French (the language decided for the interface).
import type { EnvironmentStatus, WorkspaceState } from "./data/types";

export const environmentStatus: Record<EnvironmentStatus, string> = {
  ok: "Joignable",
  stale: "Injoignable",
  incompatible: "Incompatible",
  error: "Erreur",
  unconfirmed: "Non confirmé",
};

export const workspaceState: Record<WorkspaceState, string> = {
  starting: "Démarrage",
  running: "En marche",
  stopped: "Arrêté",
  failed: "En échec",
  removing: "Suppression",
};

export const text = {
  title: "Environnements",
  skip: "Aller au contenu",
  loading: "Chargement…",
  loadFailed: "Impossible de lire les environnements.",
  retry: "Réessayer",
  none: "Aucun environnement.",
  local: "ce poste",
  noWorkspace: "Aucun atelier.",
  unknownWorkspaces: "Ateliers inconnus : aucune donnée reçue.",
  lastKnown: "Dernières données connues, reçues le",
  version: "Version",
  workspaces: (count: number) => `${count} atelier${count > 1 ? "s" : ""}`,
  caption: (environment: string) => `Ateliers de ${environment}`,
  columns: ["Atelier", "Projet", "Branche", "État", "Worktree", "URL"],
  noUrl: "Pas d'URL",
  containers: (running: number, total: number) => `${running}/${total} conteneurs`,
};
