import { describe, expect, it } from "vitest";

import type { Fact, Issue, JournalPass, Notice } from "../src/data/types";
import type { Level, Tone } from "../src/model";
import { newsOf, tellFact, tellPass } from "../src/news";

const ws = { slug: "demo-a", project: "demo", branch: "feat/a" };

describe("a line of the journal", () => {
  it.each<[Fact, string, string, string]>([
    [{ type: "environment-added" }, "environment", "ok", "Environnement box ajouté"],
    [{ type: "environment-removed" }, "environment", "info", "Environnement box retiré de Spillway"],
    [{ type: "environment-status", status: "ok" }, "environment", "ok", "box répond de nouveau"],
    [{ type: "environment-status", status: "stale" }, "environment", "danger", "Connexion perdue avec box"],
    [{ type: "environment-status", status: "incompatible" }, "environment", "warning", "Version incompatible sur box : actions bloquées"],
    [{ type: "environment-status", status: "error" }, "environment", "danger", "Erreur de box"],
    [{ type: "environment-status", status: "unconfirmed" }, "environment", "warning", "Clé d'hôte de box à confirmer"],
    [{ type: "environment-updated", from: "0.1.0", to: "0.2.0" }, "environment", "ok", "spillway-env 0.2.0 installé sur box (avant : 0.1.0)"],
    [{ type: "update-available", version: "0.2.0" }, "environment", "info", "Mise à jour 0.2.0 disponible pour box"],
    [{ type: "workspace-created", ...ws, by: "operator" }, "workspace", "ok", "Atelier feat/a créé"],
    [{ type: "workspace-state", ...ws, state: "running", code: null }, "workspace", "ok", "Atelier feat/a : en marche"],
    [{ type: "workspace-state", ...ws, state: "failed", code: "hook_failed" }, "workspace", "danger", "Atelier feat/a : en échec (hook_failed)"],
    [{ type: "workspace-removed", ...ws }, "workspace", "info", "Atelier feat/a supprimé"],
    [{ type: "project-added", project: "demo" }, "project", "ok", "Projet demo ajouté sur box"],
    [{ type: "project-removed", project: "demo" }, "project", "info", "Projet demo retiré de box"],
    [{ type: "key-revoked", project: "demo" }, "project", "warning", "Clé de déploiement de demo révoquée sur GitHub pour box"],
    [{ type: "repository-trusted", repository: "github.com/acme/demo" }, "environment", "warning", "github.com/acme/demo déclaré fiable sur box : ses agents peuvent y tourner sans isolation"],
    [{ type: "repository-untrusted", repository: "github.com/acme/demo" }, "environment", "info", "Confiance retirée à github.com/acme/demo sur box"],
    [{ type: "orchestrator-started" }, "project", "info", "Orchestrateur démarré sur box"],
    [{ type: "orchestrator-stopped" }, "project", "warning", "Orchestrateur arrêté sur box"],
    [{ type: "project-assigned", project: "demo" }, "project", "info", "demo géré par l'orchestrateur de box"],
    [{ type: "project-released", project: "demo" }, "project", "info", "demo n'est plus géré par l'orchestrateur de box"],
  ])("says %j", (fact, category, level, text) => {
    expect(tellFact(fact, "box", () => false)).toMatchObject({ category, level, text });
  });

  it("leads to the workspace while it exists, else to its environment", () => {
    const fact: Fact = { type: "workspace-created", ...ws, by: "" };
    expect(tellFact(fact, "box", (slug) => slug === "demo-a").link?.href).toBe("#/workspaces/box%2Fdemo-a");
    expect(tellFact(fact, "box", () => false).link?.href).toBe("#/environments/box");
    expect(tellFact(fact, "box", () => false).by).toBeNull();
    expect(tellFact({ type: "environment-removed" }, "box", () => false).link).toBeNull();
  });

  const pass: JournalPass = {
    rule: "nightly",
    project: "demo",
    orchestrator: "box",
    state: "ended",
    result: "done",
    reason: "done",
    duration_seconds: 68,
    task: null,
  };
  it("says how a pass of a rule ended, by its title when it is known", () => {
    expect(tellPass(pass, "Tests de nuit")).toMatchObject({ category: "rule", level: "ok", project: "demo" });
    expect(tellPass(pass, "Tests de nuit").text).toMatch(/^Règle « Tests de nuit » : /);
    expect(tellPass(pass, null).text).toContain("nightly");
    expect(tellPass({ ...pass, result: "failed" }, null).level).toBe("danger");
    expect(tellPass({ ...pass, result: "skipped" }, null).level).toBe("warning");
    expect(tellPass({ ...pass, state: "running", result: null, reason: null, duration_seconds: null }, null).level).toBe("info");
  });
});

describe("the notifications", () => {
  const base = { id: "x", at: "2026-12-23T07:00:00Z", environment: "box", read: false };
  it.each<[Notice, string, string]>([
    [{ ...base, severity: "danger", type: "run-failed", run: "r", project: "demo", label: "e2e", state: "timeout" }, "Run arrêté, délai dépassé : e2e", "#/environments/box"],
    [{ ...base, severity: "ok", type: "task-done", task: "t-1", project: "demo", title: null }, "Tâche terminée : t-1", "#/tasks/box%2Ft-1"],
    [{ ...base, severity: "ok", type: "pull-request-merged", task: "t-1", project: "demo", title: "A title", number: 8 }, "PR #8 fusionnée : A title", "#/tasks/box%2Ft-1"],
    [{ ...base, severity: "info", type: "environment-updated", from: "0.1.0", to: "0.2.0" }, "spillway-env 0.2.0 installé sur box", "#/environments/box"],
    [{ ...base, severity: "info", type: "update-available", version: "0.2.0" }, "Mise à jour 0.2.0 disponible pour box", "#/configuration/versions"],
  ])("tells %j", (notice, title, href) => {
    expect(newsOf([], [notice])).toMatchObject([{ title, href, open: false, read: false }]);
  });

  const waits = (issue: object): Issue =>
    ({ id: "i", since: base.at, severity: "warning", environment: "box", named: true, read: false, commands: [], rules: [], title: "T", ...issue }) as unknown as Issue;
  it.each<[object, Tone, Level]>([
    [{ type: "status", status: "stale", severity: "danger" }, "failure", "danger"],
    [{ type: "status", status: "error", severity: "danger" }, "failure", "danger"],
    [{ type: "status", status: "incompatible" }, "failure", "danger"],
    [{ type: "status", status: "unconfirmed" }, "grant", "warning"],
    [{ type: "task-failed", severity: "danger" }, "failure", "danger"],
    [{ type: "workspace-failed", severity: "danger" }, "failure", "danger"],
    [{ type: "check", check: "disk" }, "failure", "danger"],
    [{ type: "task-approval" }, "grant", "warning"],
    [{ type: "limit" }, "grant", "warning"],
    [{ type: "cpu" }, "grant", "warning"],
    [{ type: "memory" }, "grant", "warning"],
    [{ type: "workspace-containers" }, "grant", "warning"],
    [{ type: "warning" }, "grant", "warning"],
    [{ type: "update" }, "grant", "warning"],
    [{ type: "key-revoked" }, "grant", "warning"],
    [{ type: "github-rules" }, "grant", "warning"],
    [{ type: "github-rules", severity: "danger" }, "failure", "danger"],
    [{ type: "task-review" }, "review", "warning"],
    [{ type: "task-publish" }, "review", "warning"],
    [{ type: "task-decide" }, "review", "warning"],
    [{ type: "commands" }, "command", "warning"],
  ])("gives %j the colour of what it asks for", (issue, tone, level) => {
    expect(newsOf([waits(issue)], [])).toMatchObject([{ tone, level, open: true }]);
  });

  it("never takes a colour from the words of an agent, and gives none to what has ended", () => {
    const title = "danger: commands";
    expect(newsOf([waits({ type: "task-review", title })], [])).toMatchObject([{ tone: "review" }]);
    const [done] = newsOf([], [{ ...base, severity: "ok", type: "task-done", task: "t", project: "demo", title }]);
    expect(done).toMatchObject({ level: "ok" });
    expect(done?.tone).toBeUndefined();
  });

  it("puts the newest first, whatever the precision of its time, and the problems first at the same time", () => {
    const issue = (id: string, since: string): Issue => ({
      id,
      since,
      severity: "danger",
      environment: "box",
      named: true,
      read: true,
      type: "status",
      status: "stale",
    }) as Issue;
    const done: Notice = { ...base, severity: "ok", type: "task-done", task: "t", project: "demo", title: "T" };
    const news = newsOf([issue("old", "2026-12-23T06:00:00.123Z"), issue("same", "2026-12-23T07:00:00.000Z")], [done]);
    expect(news.map((n) => [n.id, n.open])).toEqual([["same", true], ["x", false], ["old", true]]);
  });
});
