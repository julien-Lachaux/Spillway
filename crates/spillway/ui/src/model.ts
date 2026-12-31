// What the view derives to display the data. What needs attention and the grouping of projects
// are computed by the Rust core.
import type { InjectionKey, Ref } from "vue";

import type {
  EnvironmentSnapshot,
  GroupValue,
  Issue,
  JournalEntry,
  JournalLine,
  KnownGroup,
  Orchestrator,
  ProjectGroup,
  ProjectRules,
  Repository,
  Role,
  Rule,
  Task,
  TaskState,
  TrackedTask,
  WelcomeStep,
  Workspace,
} from "./data/types";
import { environmentReason, workspaceReason } from "./failure";
import { href } from "./route";
import { checkFailure, overviewText, publishText, rulesetState, text, warningText } from "./strings";

/** Default resource alert thresholds (2026-12-19): client configuration. */
export const thresholds = { cpu: 85, memory: 85 };

/** Those of the configuration, given by the app to what draws a measure. */
export const thresholdsKey: InjectionKey<Ref<typeof thresholds>> = Symbol("thresholds");
/** By environment name: what it has of its own instead of the global threshold. */
export type OwnThresholds = Record<string, Partial<typeof thresholds>>;
export const ownThresholdsKey: InjectionKey<Ref<OwnThresholds>> = Symbol("own thresholds");

/** The steps of the first launch, in order. */
export const welcomeSteps: WelcomeStep[] = ["environment", "github", "project"];

export function environmentName(environment: EnvironmentSnapshot): string {
  return environment.name ?? environment.address ?? "?";
}

/**
 * A run labelled as from this workspace: `tests-start` labels with the slug, `runq-remote`
 * with `<worktree folder>@<branch>` unless a label is given.
 */
export function launchedFrom(run: { task: string }, slug: string): boolean {
  return run.task === slug || run.task.startsWith(`${slug}@`);
}

/** An environment whose roles are not known is taken to run workspaces, unless it is not one. */
export function hasRole(environment: EnvironmentSnapshot, role: Role): boolean {
  if (environment.status === "absent") return false;
  const roles = environment.info?.roles;
  return roles ? roles.includes(role) : role === "dev";
}

/**
 * Whether agents of the agent account can reach more there than their own project: a task at the highest
 * level then needs isolation, even for a trusted repository. As `spillway-env` judges it.
 */
export function isShared(environment: EnvironmentSnapshot): boolean {
  const roles = environment.info?.roles;
  const alone = roles?.length === 1 && roles[0] === "dev" && environment.repositories?.length === 1;
  return environment.address === null || !alone;
}

export function memoryPercent(used: number, total: number): number {
  return total > 0 ? Math.round((used / total) * 100) : 0;
}

/** Workspaces and their limit on the `dev` environments whose data is known. */
export function workspaceLoad(environments: EnvironmentSnapshot[]) {
  let used = 0;
  let limit = 0;
  let count = 0;
  for (const environment of environments) {
    if (!environment.info || !environment.workspaces || !hasRole(environment, "dev")) continue;
    used += environment.workspaces.length;
    limit += environment.info.limits.max_workspaces;
    count += 1;
  }
  return { used, limit, count };
}

/**
 * Where a task runs, `null` while it is not chosen. `local`, for an orchestrator, is its own
 * environment.
 */
export function executionEnvironment({ orchestrator, task }: TrackedTask): string | null {
  if (task.environment === "automatic") return null;
  return task.environment === "local" ? orchestrator : task.environment;
}

/** Whether the orchestrator still has something to do with a task: a failed one is never taken again. */
export const atWork = ({ task }: TrackedTask) => task.state !== "done" && task.state !== "failed";

/** The workspace where a task's work can be tried: the review's, else the task's own. */
export function taskWorkspace(tracked: TrackedTask, environments: EnvironmentSnapshot[]) {
  const slug = tracked.task.review?.workspace ?? tracked.task.workspace;
  const name = executionEnvironment(tracked);
  if (slug === null || name === null) return null;
  const environment = environments.find((e) => e.name === name);
  const workspace = environment?.workspaces?.find((w) => w.slug === slug);
  return { slug, environment: name, reachable: environment?.status === "ok", workspace };
}

/**
 * The repository (`owner/name`) of a task's project, as an approval names it. `null` when no
 * environment gave it, or when they do not agree: the operator could not tell what they approve.
 */
export function repositoryOf(project: string, repositories: Repository[]): string | null {
  const found = new Set(
    repositories
      .filter((r) => r.project.split("/").pop() === project)
      .map((r) => r.remote.slice(r.remote.indexOf("/") + 1)),
  );
  return found.size === 1 ? [...found][0]! : null;
}

/** The address of a Trello card, only for an id that can be nothing else than one. */
export function cardUrl(id: string): string | null {
  return /^[A-Za-z0-9]+$/.test(id) ? `https://trello.com/c/${id}` : null;
}

/** Whether something runs for the task: a session, its tests or a reviewer. */
export function isAtWork(task: Task): boolean {
  return (
    task.state === "running" ||
    task.review?.state === "running" ||
    (task.state === "waiting" && task.attempts.at(-1)?.outcome === null)
  );
}

/** Reviewed, and what became of its pull request. A merge ends the task: `null` like the others. */
export type Phase = "ready" | "open" | "closed";

export function phaseOf(task: Task): Phase | null {
  if (task.state !== "review" || task.waiting_reason !== "publication") return null;
  if (!task.pull_request) return "ready";
  return task.pull_request.state === "closed" ? "closed" : "open";
}

/** The projects the orchestrators manage, each with the tasks it has there. */
export function orchestratorProjects(orchestrators: Orchestrator[], tasks: TrackedTask[]) {
  return orchestrators.flatMap((orchestrator) =>
    orchestrator.projects.map((name) => {
      const own = tasks.filter(
        (t) => t.orchestrator === orchestrator.environment && t.task.project === name,
      );
      // What is to be published is counted apart from what is being reviewed.
      const count = (state: TaskState | "publish") =>
        own.filter(({ task }) => (phaseOf(task) === "ready" ? "publish" : task.state) === state).length;
      // Stopped alone, while its orchestrator runs.
      const stopped = orchestrator.stopped.includes(name);
      const state = stopped && orchestrator.state === "running" ? "stopped" : orchestrator.state;
      const atWork = own.filter((t) => isAtWork(t.task)).map((t) => t.task.title);
      return { name, orchestrator, stopped, state, atWork, total: own.length, count };
    }),
  );
}

export type Level = "ok" | "info" | "warning" | "danger";

/** A warning and an error are drawn (`.glyph` in theme.css), not written. */
export const levelGlyph: Record<Level, string> = { ok: "●", info: "·", warning: "", danger: "" };

/** How an attempt of the journal reads: how it ended, else information. */
export function journalLevel(entry: JournalEntry): Level {
  if (entry.event === "finish") {
    return entry.outcome === "done" ? "ok" : entry.outcome === "quota" ? "warning" : "danger";
  }
  if (entry.event === "review") {
    return entry.verdict === "accepted" ? "ok" : entry.verdict === "changes" ? "warning" : "danger";
  }
  return "info";
}

type AttemptLine = Extract<JournalLine, { entry: JournalEntry }>;

/** The attempts with what only the start of each says: its task, project and agent. */
export function journalLines(all: JournalLine[]) {
  const lines = all.filter((line): line is AttemptLine => "entry" in line);
  const starts = new Map(
    lines.flatMap((l) =>
      l.entry.event === "start" ? [[`${l.environment}/${l.entry.id}`, l.entry] as const] : [],
    ),
  );
  return lines.map((line) => {
    const start = starts.get(`${line.environment}/${line.entry.id}`);
    return {
      ...line,
      level: journalLevel(line.entry),
      task: line.entry.event === "approve" ? line.entry.task : (start?.task ?? null),
      project: start?.project ?? null,
      agent: start?.agent ?? null,
    };
  });
}

/** An issue of the core, in the words of the interface. */
export function describe(issue: Issue) {
  const name = issue.environment;
  const words = (title: string, detail: string, task?: string) => ({
    title,
    detail,
    href:
      task !== undefined
        ? href("tasks", `${name}/${task}`)
        : issue.named
          ? href("environments", name)
          : null,
  });
  switch (issue.type) {
    case "status":
      return words(text.issue[issue.status](name), environmentReason(issue));
    case "limit":
      return words(text.issue.limit(name), text.issue.limitDetail(issue.used, issue.limit));
    case "cpu":
    case "memory":
      return words(
        text.issue.threshold(text.measure[issue.type], name),
        text.issue.thresholdDetail(issue.value, issue.threshold),
      );
    case "workspace-failed":
      return words(text.issue.failed(issue.slug), workspaceReason(issue.code));
    case "workspace-containers":
      return words(text.issue.containers(issue.slug), name);
    case "check":
      return words(text.issue.check(name), checkFailure[issue.check] ?? issue.message);
    case "warning":
      return words(text.issue.warning(name), warningText[issue.code] ?? issue.message);
    case "update":
      return words(text.issue.update(name, issue.version), issue.message ?? "");
    case "task-failed":
      return words(text.issue.taskFailed(issue.title), issue.error ?? name, issue.task);
    case "task-approval":
      return words(text.issue.taskApproval(issue.title), name, issue.task);
    case "task-review":
      return words(text.issue.taskReview(issue.title), name, issue.task);
    case "task-publish":
      return words(publishText.issue(issue.title), publishText.issueDetail(issue.project), issue.task);
    case "task-decide":
      return words(publishText.decide(issue.title), publishText.decideDetail(issue.project, issue.number), issue.task);
    case "commands":
      return {
        title: text.issue.commands(issue.commands.length),
        detail: text.issue.commandsDetail(
          issue.commands.map((c) => `${c.command} de ${c.project}`).join(", "),
          name,
        ),
        href: href("approvals"),
      };
    case "key-revoked":
      return {
        title: text.issue.keyRevoked(issue.project),
        detail: text.issue.keyRevokedDetail(name),
        href: href("projects", issue.project),
      };
    case "github-rules":
      return {
        title: text.issue.githubRules(issue.rules.length, issue.project),
        detail: `${issue.rules.map((r) => `${r.name} (${rulesetState[r.state].toLowerCase()})`).join(", ")}.`,
        href: href("projects", issue.project),
      };
  }
}

/** What an issue asks for, which gives its colour: a failure (red), a grant or something to watch
 * (yellow), a review or a publication of code (blue), commands to approve (pink). Never green, and never
 * from the words of an agent: only from the type of the issue and the severity the core gives it. */
export type Tone = "failure" | "grant" | "review" | "command";
export function toneOf(issue: Issue): Tone {
  switch (issue.type) {
    case "commands":
      return "command";
    case "task-review":
    case "task-publish":
    case "task-decide":
      return "review";
    case "task-approval":
      return "grant";
    case "status":
      return issue.status === "unconfirmed" ? "grant" : "failure";
    case "check":
    case "task-failed":
    case "workspace-failed":
      return "failure";
    case "limit":
    case "cpu":
    case "memory":
    case "workspace-containers":
    case "warning":
    case "update":
    case "key-revoked":
    case "github-rules":
      return issue.severity === "danger" ? "failure" : "grant";
  }
}

/** Where the one button of an issue leads on the overview, named after what it shows. */
export function issueTarget(issue: Issue): { label: string; href: string } | null {
  const name = issue.environment;
  const to = (label: keyof typeof overviewText.see, ...where: Parameters<typeof href>) => ({
    label: overviewText.see[label],
    href: href(...where),
  });
  const environment = issue.named ? to("environment", "environments", name) : null;
  switch (issue.type) {
    case "status":
      return issue.status === "incompatible" ? to("versions", "configuration", "versions") : environment;
    case "update":
      return to("versions", "configuration", "versions");
    case "limit":
      return environment;
    case "workspace-failed":
    case "workspace-containers":
      return issue.named ? to("workspace", "workspaces", `${name}/${issue.slug}`) : null;
    case "task-failed":
    case "task-approval":
    case "task-review":
    case "task-publish":
    case "task-decide":
      return to("task", "tasks", `${name}/${issue.task}`);
    case "commands":
      return to("approvals", "approvals");
    case "key-revoked":
    case "github-rules":
      return to("project", "projects", issue.project);
    case "cpu":
    case "memory":
    case "check":
    case "warning":
      return environment;
  }
}

/** The `dev` environments whose runs go to this one. */
export function feeders(environments: EnvironmentSnapshot[], runner: string): EnvironmentSnapshot[] {
  return environments.filter((e) => e.info?.runner === runner);
}

export type Named = EnvironmentSnapshot & { name: string };

export interface Project {
  id: string;
  group: string | null;
  clones: { environment: Named; repository: Repository }[];
  workspaces: { environment: Named; workspace: Workspace }[];
}

/** The core's project, with the snapshot of each environment it names. */
export function linked(project: ProjectGroup, environments: EnvironmentSnapshot[]): Project {
  const named = <T extends { environment: string }>(items: T[]) =>
    items.flatMap((item) => {
      const found = environments.find((e): e is Named => e.name === item.environment);
      return found ? [{ ...item, environment: found }] : [];
    });
  return { ...project, clones: named(project.clones), workspaces: named(project.workspaces) };
}

/** Named environments that run workspaces but never said which ones, or which repositories they hold. */
export function unread(environments: EnvironmentSnapshot[], what: "repositories" | "workspaces"): string[] {
  return environments
    .filter((e) => e.name !== null && hasRole(e, "dev") && !e[what])
    .map(environmentName);
}

/** Whether a version is at least another one, both `x.y.z`; `null`: not comparable. */
export function atLeast(version: string, minimum: string): boolean | null {
  const parts = (v: string) => /^(\d+)\.(\d+)\.(\d+)$/.exec(v)?.slice(1).map(Number);
  const [a, b] = [parts(version), parts(minimum)];
  if (!a || !b) return null;
  for (let i = 0; i < 3; i++) if (a[i] !== b[i]) return a[i]! > b[i]!;
  return true;
}

/** The id of a Trello card, from its address or given alone; `null`: it is neither. */
export function cardId(value: string): string | null {
  const found = /^https:\/\/trello\.com\/c\/([A-Za-z0-9]+)(?:\/[^\s?#]*)?$/.exec(value);
  if (found) return found[1]!;
  return /^[A-Za-z0-9]+$/.test(value) ? value : null;
}

/** The orchestrators name a project by its last part, without its group. */
export const shortName = (project: string): string => project.slice(project.lastIndexOf("/") + 1);

/** What an orchestrator that manages the project calls it; `undefined`: this one does not. */
export const managedName = (orchestrator: Orchestrator, project: string): string | undefined =>
  orchestrator.projects.find((name) => name === shortName(project));

/** The project of this identifier, else the only one an orchestrator can call by this name. */
export function projectNamed<P extends { id: string }>(projects: P[], name: string): P | null {
  const exact = projects.find((p) => p.id === name);
  if (exact) return exact;
  const short = projects.filter((p) => shortName(p.id) === name);
  return short.length === 1 ? short[0]! : null;
}

/**
 * The project with its group, when an attempt or a rule names it without: as `environment` holds
 * it, else as the others do. The name stays as given when they do not agree on one.
 */
export function groupedName(name: string, environment: string, environments: EnvironmentSnapshot[]): string {
  const held = (from: EnvironmentSnapshot[]) => [
    ...new Set(from.flatMap((e) => e.repositories ?? []).flatMap((r) => (shortName(r.project) === name ? [r.project] : []))),
  ];
  const here = held(environments.filter((e) => e.name === environment));
  const found = here.length ? here : held(environments);
  return found.length === 1 ? found[0]! : name;
}

export const rulesOf = (all: ProjectRules[], project: string): ProjectRules | null =>
  all.find((p) => p.project === project) ?? all.find((p) => p.project === shortName(project)) ?? null;

export const isEnabled = (rule: Rule): boolean => rule.environments.some((e) => e.enabled);

/** The definition of an agent, on the page of its project. */
export const agentHref = (project: string, agent: string): string => href("projects", project, `agent-${agent}`);

/** An argv as it is read: an argument that is not plain is quoted. Nothing runs this text. */
export const commandText = (argv: string[]): string =>
  argv.map((a) => (/^[A-Za-z0-9_@%+=:,./-]+$/.test(a) ? a : JSON.stringify(a))).join(" ");

/** A repository as GitHub names it; another forge keeps its name in front. */
export const repositoryName = (remote: string) => remote.replace(/^github\//, "");

/** `owner/repo`, or `<forge>/<owner>/…/<repo>`: the environment has the last word. */
export function isRepository(value: string): boolean {
  const parts = value.split("/");
  const plain = parts.every((p) => /^[\w.-]+$/.test(p) && !p.includes("..") && p !== ".");
  return plain && (parts.length === 2 || (parts.length > 2 && ["github", "gitlab"].includes(parts[0]!)));
}

/** The name of a new group; one that exists may have any name its environment took. */
export const isGroupName = (name: string, exists: boolean) => exists || /^[a-z0-9][a-z0-9-]{0,99}$/.test(name);

/** What a group is, when no environment contradicts it. */
export const agreed = (group: KnownGroup): GroupValue | null => (group.values.length === 1 ? group.values[0]! : null);
