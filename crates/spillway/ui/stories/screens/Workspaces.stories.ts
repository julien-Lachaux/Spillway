import type { Meta } from "@storybook/vue3-vite";

import type { BranchPullRequest } from "../../src/data/types";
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
const LOGIN = "local/demo-site-fix-login";
const README = "local/demo-lib-docs-readme";
const login = "#/workspaces/local%2Fdemo-site-fix-login";
const readme = "#/workspaces/local%2Fdemo-lib-docs-readme";
const COMMIT = "8d31e7c2".repeat(5);
/** The pull request of a workspace; a merged one has often lost its branch. */
const request = (number: number, title: string, state: BranchPullRequest["state"], commit = COMMIT) => ({
  branch: state !== "merged",
  pull_request: { number, title, state, commit },
});
const ofLogin = (state: BranchPullRequest["state"]) => ({
  data: { on_github: { [LOGIN]: request(43, "Refuse an expired session at sign-in", state) } },
});
const create = "Créer une pull request…";
const send = (title: string) => [create, { field: "Titre de la pull request", value: title }, "Créer la pull request"];
export const PullRequests = screen("Pull requests des ateliers d’un projet", "#/projects/demo-site", {
  data: {
    on_github: {
      ...ofLogin("open").data.on_github,
      "dev-server-1/demo-site-feat-search": request(41, "Search by category", "draft"),
      "dev-server-1/demo-site-feat-export": request(39, "Export the orders", "merged"),
    },
  },
  at: /^Ateliers$/,
});
export const Recap = screen("Créer une pull request : récapitulatif", login, { then: [create] });
export const Workflows = screen("Créer une pull request : workflows modifiés", readme, {
  data: { branches: { [README]: { workflows: true } } },
  then: [create],
});
export const TasksUnread = screen("Pull request, tâches d’un environnement non lues", login, { scenario: "unreachable" });
export const ByTask = screen("Pull request fermée, tâche encore en cours", "#/workspaces/dev-server-1%2Fdemo-site-feat-search", {
  data: { on_github: { "dev-server-1/demo-site-feat-search": request(41, "Search by category", "closed") } },
});
export const NeverPushed = screen("Branche pas encore sur GitHub", readme);
export const Pushed = screen("Branche déjà sur GitHub", readme, {
  data: { branches: { [README]: { pushed: true } }, on_github: { [README]: { branch: true, pull_request: null } } },
});
export const Uncommitted = screen("Rien de commité", login, { data: { branches: { [LOGIN]: { commits: 0 } } } });
export const Opened = screen("Pull request créée", readme, { then: send("Expired session") });
export const Forbidden = screen("Permission GitHub manquante", readme, { then: send("forbidden") });
export const Draft = screen("Pull request en brouillon", login, ofLogin("draft"));
export const Open = screen("Pull request ouverte", login, ofLogin("open"));
export const Merged = screen("Pull request fusionnée", readme, {
  data: { on_github: { [README]: request(36, "Explain how to install the library", "merged") } },
});
export const WentOn = screen("Branche continuée après la fusion", readme, {
  data: { on_github: { [README]: request(36, "Explain how to install the library", "merged", "a".repeat(40)) } },
});
export const Closed = screen("Pull request fermée", login, ofLogin("closed"));
export const New = screen("Nouvel atelier", "#/workspaces/new");
