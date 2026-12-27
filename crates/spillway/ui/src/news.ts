// What happened, in the words of the interface: the lines of the journal and the notifications.
// Titles, branches and labels come from an agent or a repository: shown as text, never as markup.
import type { Fact, Issue, JournalPass, Notice } from "./data/types";
import { duration } from "./format";
import { describe, toneOf, type Level, type Tone } from "./model";
import { href } from "./route";
import { passReason, passResult, passState } from "./strings";

/** Where a line of the journal belongs, as its filter offers it. */
export type Category = "start" | "finish" | "review" | "approve" | "workspace" | "rule" | "environment" | "project";
export const categoryName: Record<Category, string> = {
  start: "Début",
  finish: "Fin",
  review: "Revue",
  approve: "Validation",
  workspace: "Atelier",
  rule: "Règle",
  environment: "Environnement",
  project: "Projet",
};

export interface Told {
  category: Category;
  level: Level;
  text: string;
  project: string | null;
  /** Who did it: `operator`, or an agent. `null`: not known. */
  by: string | null;
  link: { label: string; href: string } | null;
}

const statusWords: Record<Extract<Fact, { type: "environment-status" }>["status"], [Level, (name: string) => string]> = {
  ok: ["ok", (name) => `${name} répond de nouveau`],
  stale: ["danger", (name) => `Connexion perdue avec ${name}`],
  absent: ["info", () => "spillway-env n'est pas installé sur ce poste"],
  incompatible: ["warning", (name) => `Version incompatible sur ${name} : actions bloquées`],
  error: ["danger", (name) => `Erreur de ${name}`],
  unconfirmed: ["warning", (name) => `Clé d'hôte de ${name} à confirmer`],
};

const workspaceWords: Record<Extract<Fact, { type: "workspace-state" }>["state"], [Level, string]> = {
  starting: ["info", "démarrage"],
  running: ["ok", "en marche"],
  stopped: ["info", "arrêté"],
  failed: ["danger", "en échec"],
  removing: ["info", "suppression en cours"],
};

/** What the workstation observed. `exists`: whether a workspace is still there to be opened. */
export function tellFact(fact: Fact, environment: string, exists: (slug: string) => boolean): Told {
  const toEnvironment = { label: `Ouvrir l'environnement ${environment}`, href: href("environments", environment) };
  const of = (category: Category, level: Level, text: string, more: Partial<Told> = {}): Told => ({
    category,
    level,
    text,
    project: null,
    by: null,
    link: toEnvironment,
    ...more,
  });
  switch (fact.type) {
    case "environment-added":
      return of("environment", "ok", `Environnement ${environment} ajouté`);
    case "environment-removed":
      return of("environment", "info", `Environnement ${environment} retiré de Spillway`, { link: null });
    case "environment-status": {
      const [level, words] = statusWords[fact.status];
      return of("environment", level, words(environment));
    }
    case "environment-updated":
      return of("environment", "ok", `spillway-env ${fact.to} installé sur ${environment} (avant : ${fact.from})`);
    case "update-available":
      return of("environment", "info", `Mise à jour ${fact.version} disponible pour ${environment}`, {
        link: { label: "Ouvrir les versions", href: href("configuration", "versions") },
      });
    case "workspace-created":
    case "workspace-state":
    case "workspace-removed": {
      const more = {
        project: fact.project,
        link: exists(fact.slug)
          ? { label: `Ouvrir l'atelier ${fact.branch}`, href: href("workspaces", `${environment}/${fact.slug}`) }
          : toEnvironment,
      };
      if (fact.type === "workspace-created") {
        return of("workspace", "ok", `Atelier ${fact.branch} créé`, { ...more, by: fact.by || null });
      }
      if (fact.type === "workspace-removed") return of("workspace", "info", `Atelier ${fact.branch} supprimé`, more);
      const [level, words] = workspaceWords[fact.state];
      const why = fact.code ? ` (${fact.code})` : "";
      return of("workspace", level, `Atelier ${fact.branch} : ${words}${why}`, more);
    }
    case "repository-trusted":
      return of("environment", "warning", `${fact.repository} déclaré fiable sur ${environment} : ses agents peuvent y tourner sans isolation`);
    case "repository-untrusted":
      return of("environment", "info", `Confiance retirée à ${fact.repository} sur ${environment}`);
    case "orchestrator-started":
      return of("project", "info", `Orchestrateur démarré sur ${environment}`);
    case "orchestrator-stopped":
      return of("project", "warning", `Orchestrateur arrêté sur ${environment}`);
  }
  const { project } = fact;
  const more = { project, link: { label: `Ouvrir le projet ${project}`, href: href("projects", project) } };
  switch (fact.type) {
    case "project-added":
      return of("project", "ok", `Projet ${project} ajouté sur ${environment}`, more);
    case "project-removed":
      return of("project", "info", `Projet ${project} retiré de ${environment}`, more);
    case "key-revoked":
      return of("project", "warning", `Clé de déploiement de ${project} révoquée sur GitHub pour ${environment}`, more);
    case "project-assigned":
      return of("project", "info", `${project} géré par l'orchestrateur de ${environment}`, more);
    case "project-released":
      return of("project", "info", `${project} n'est plus géré par l'orchestrateur de ${environment}`, more);
  }
}

/** A pass of a rule. `title`: its name for people, when the rules were read. */
export function tellPass(pass: JournalPass, title: string | null): Told {
  const { result, state, reason, duration_seconds: seconds } = pass;
  const level = result === "done" ? "ok" : result === "failed" ? "danger" : result === "skipped" ? "warning" : "info";
  const ended = result ? passResult[result] : state === "ended" ? "" : passState[state];
  const why = result && result !== "done" && reason ? (passReason[reason] ?? reason) : null;
  const details = [why, result !== "skipped" && seconds !== null ? duration(seconds) : null].filter(Boolean).join(", ");
  const name = title ?? pass.rule;
  return {
    category: "rule",
    level,
    text: `Règle « ${name} » : ${ended.toLowerCase()}${details ? ` (${details})` : ""}`,
    project: pass.project,
    by: null,
    link: { label: `Ouvrir la règle ${name}`, href: href("rules", pass.project) },
  };
}

/** A notification: a problem that still holds, or something that has ended. */
export interface News {
  id: string;
  at: string;
  level: Level;
  /** What a problem that still holds asks for; what has ended has none. */
  tone?: Tone;
  kind: string;
  title: string;
  detail: string;
  href: string | null;
  read: boolean;
  /** Still to be handled: it is on the overview too. */
  open: boolean;
}

const issueKind: Record<Issue["type"], string> = {
  status: "Environnement",
  limit: "Environnement",
  cpu: "Seuil",
  memory: "Seuil",
  "workspace-failed": "Atelier",
  "workspace-containers": "Atelier",
  check: "Environnement",
  warning: "Environnement",
  update: "Mise à jour",
  "task-failed": "Tâche",
  "task-approval": "Tâche",
  "task-review": "Revue",
  "task-publish": "Publication",
  "task-decide": "Publication",
  "key-revoked": "Projet",
  "github-rules": "Projet",
  commands: "Validation",
};

const runWords: Record<Extract<Notice, { type: "run-failed" }>["state"], string> = {
  failed: "Run en échec",
  timeout: "Run arrêté, délai dépassé",
  disconnected: "Run interrompu, connexion perdue",
};

function tellNotice(notice: Notice): Pick<News, "kind" | "title" | "detail" | "href"> {
  const name = notice.environment;
  switch (notice.type) {
    case "run-failed":
      return {
        kind: "Run",
        title: `${runWords[notice.state]} : ${notice.label || notice.run}`,
        detail: `${notice.project} sur ${name}`,
        href: href("environments", name),
      };
    case "task-done":
      return {
        kind: "Tâche",
        title: `Tâche terminée : ${notice.title ?? notice.task}`,
        detail: notice.project,
        href: href("tasks", `${name}/${notice.task}`),
      };
    case "pull-request-merged":
      return {
        kind: "PR",
        title: `PR #${notice.number} fusionnée : ${notice.title ?? notice.task}`,
        detail: notice.project,
        href: href("tasks", `${name}/${notice.task}`),
      };
    case "environment-updated":
      return {
        kind: "Mise à jour",
        title: `spillway-env ${notice.to} installé sur ${name}`,
        detail: `Version précédente : ${notice.from}`,
        href: href("environments", name),
      };
    case "update-available":
      return {
        kind: "Mise à jour",
        title: `Mise à jour ${notice.version} disponible pour ${name}`,
        detail: "C'est la version de ce poste.",
        href: href("configuration", "versions"),
      };
  }
}

/** Every notification, the newest first; at the same time, the problems before the rest. */
export function newsOf(issues: Issue[], notices: Notice[]): News[] {
  const all: News[] = [
    ...issues.map((issue) => {
      const { title, detail, href } = describe(issue);
      const { id, read, since: at } = issue;
      const tone = toneOf(issue);
      const level: Level = tone === "failure" ? "danger" : "warning";
      return { id, at, level, tone, read, title, detail, href, kind: issueKind[issue.type], open: true };
    }),
    ...notices.map((notice) => {
      const { id, at, read, severity: level } = notice;
      return { id, at, level, read, ...tellNotice(notice), open: false };
    }),
  ];
  return all.sort((a, b) => Date.parse(b.at) - Date.parse(a.at));
}
