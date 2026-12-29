// What the view receives. `EnvironmentInfo` and `Workspace` mirror the contract types of
// `spillway-common` (`environment.info`, `workspace.list`), with the same JSON names;
// `EnvironmentSnapshot` follows what `spillway env ls` reports for each environment.

export type Role = "dev" | "runner" | "orchestrator" | "sensei";

/** `identity.status`: whether each part of the Git identity is set. */
export interface IdentityStatus {
  operator_set: boolean;
  use_config_only: boolean;
  emails: { github: boolean; gitlab: boolean };
}

export interface EnvironmentInfo {
  name: string;
  kind: "local" | "remote";
  roles: Role[] | null;
  runner: string | null;
  os: string | null;
  engine: string | null;
  version: string;
  domain: string;
  url_scheme: string;
  limits: {
    max_workspaces: number;
    ceiling: number | null;
    max_runs: number | null;
    runs_ceiling: number | null;
    editable: boolean;
  };
  usage: { workspaces: number | null };
  auto_update: "off" | "patch" | "minor" | null;
  update: {
    version: string;
    state: "pending" | "waiting" | "done" | "refused" | "failed";
    message: string | null;
  } | null;
  operator_set: boolean;
  warnings: { code: string; message: string }[];
}

export type WorkspaceState = "starting" | "running" | "stopped" | "failed" | "removing";

/** Where a start is. `unrecognised`: a step added by a newer `spillway-env`. */
export type StartStep = "worktree" | "containers" | "route" | "unrecognised";

export interface Workspace {
  slug: string;
  project: string;
  branch: string;
  worktree: string;
  /** `null`: the project declares no `workspace.up`. */
  url: string | null;
  state: WorkspaceState;
  /** The step of the start in progress or failed; `null` else, and from an older environment. */
  step: StartStep | null;
  error: { code: string; message: string } | null;
  containers: { running: number; total: number };
  warnings: {
    code: string;
    container: string;
    criterion: number;
    resource: string;
    value: number;
    limit: number;
  }[];
  created_at: string;
  created_by: string;
}

/**
 * `stale`: unreachable, what is shown is the last known data, if any.
 * `absent`: this workstation, without a `spillway-env`, that never answered; not a failure.
 * `incompatible`: no contract in common; blocking.
 * `unconfirmed`: listed by address only, without a confirmed host key.
 */
export type EnvironmentStatus = "ok" | "stale" | "absent" | "incompatible" | "error" | "unconfirmed";

/** `environment.stats`: one sample. */
export interface EnvironmentStats {
  cpu_percent: number;
  cpus: number;
  mem_used_bytes: number;
  mem_total_bytes: number;
  sampled_at: string;
}

/** `environment.history`: one point per step that has records; a gap has none. */
export interface History {
  from: string;
  to: string;
  step: number;
  points: {
    time: string;
    cpu_percent_mean: number;
    cpu_percent_max: number;
    mem_used_bytes_mean: number;
    mem_used_bytes_max: number;
  }[];
}

export interface Check {
  id: "settings" | "engine" | "proxy" | "identity" | "runner" | "queue" | "isolation" | "metrics" | "approvals";
  ok: boolean;
  message: string;
}

export type RunState =
  | "waiting"
  | "running"
  | "done"
  | "failed"
  | "cancelled"
  | "timeout"
  | "disconnected";

/** One entry of `run.list` (runner role). The Rust types do not have it yet. */
export interface Run {
  id: string;
  project: string;
  /** `null`: the queue did not record it. */
  commit: string | null;
  task: string;
  state: RunState;
  exit_code: number | null;
  started_at: string | null;
  finished_at: string | null;
  source: string;
}

/** One entry of `repo.list`. */
export interface Repository {
  /** `[<group>/]<project>`. */
  project: string;
  forge: string;
  dir: string;
  remote: string;
  default_branch: string | null;
  /** Only the fingerprint: `read` and `write` come from `repo.check`, not asked here. */
  key: { fingerprint: string | null };
  has_up_command: boolean;
  min_version: string | null;
  last_fetch: string | null;
  /** Which of its agents must be isolated there; `always`: untrusted. Absent: too old to tell. */
  isolation_required?: "never" | "top_level" | "always";
}

/** One entry of `worktree.list`. */
export interface Worktree {
  path: string;
  project: string;
  branch: string | null;
  workspace: string | null;
  /** The clone itself. */
  main: boolean;
  dirty: boolean;
  /** `null`: Git could not tell; the worktree then counts as dirty. */
  dirty_files: number | null;
  /** `null` without an upstream. */
  ahead: number | null;
}

/** One entry of `route.list`; `host` is the HTTP host name, `null` for a file without one. */
/** What `workspace.up` takes, and where. */
export interface NewWorkspace {
  environment: string;
  project: string;
  branch: string;
  /** The default branch of the repository when left out. */
  base?: string;
}

export interface Route {
  host: string | null;
  url: string | null;
  workspace: string | null;
  status: number | null;
  responds: boolean | null;
}

/** One container of `workspace.stats`. The measures are `null` when it does not run. */
export interface ContainerUsage {
  name: string;
  state: string;
  cpu_percent: number | null;
  mem_bytes: number | null;
  mem_limit_bytes: number | null;
  pids: number | null;
  limits: { cpus: number; memory: string; pids: number; origin: "project" | "environment" } | null;
}

/** One line of `workspace.logs`. Untrusted text, shown as is. */
export interface LogEntry {
  container: string;
  time: string;
  text: string;
}

export interface EnvironmentSnapshot {
  /** `null` only when `unconfirmed`. */
  name: string | null;
  /** `null` for the local environment. */
  address: string | null;
  /** The pinned SSH host key of a remote environment. */
  fingerprint?: string | null;
  status: EnvironmentStatus;
  /** Why the status is not `ok`. */
  reason: string | null;
  /** The code of that reason. */
  code?: string | null;
  version: string | null;
  /** UTC, RFC 3339. */
  last_contact: string | null;
  info: EnvironmentInfo | null;
  /** Last known sample and checks; `null`: never read. */
  stats: EnvironmentStats | null;
  checks: Check[] | null;
  repositories: Repository[] | null;
  /** `null`: never read, or its `spillway-env` does not know them. */
  groups?: Group[] | null;
  /** `null`: never read. */
  workspaces: Workspace[] | null;
  /** The commands that wait for the operator's approval; absent or `null`: not known. */
  approvals?: Unapproved[] | null;
}

/** A command that is not launched until the operator approves it. */
export interface Unapproved {
  project: string;
  command: string;
  /** The workspaces that declare it so; none when it comes from the clone alone. */
  workspaces: string[];
  fingerprint: string;
}

export type DiffLine =
  | { kind: "same" | "added" | "removed"; text: string }
  /** Unchanged lines that are not shown. */
  | { kind: "skipped"; count: number };

/** One command to approve, with the content of the files it covers. The texts come from an agent. */
export interface ToApprove extends Unapproved {
  environment: string;
  argv: string[];
  /** The arguments approved last from this workstation, when they are others. */
  argv_before: string[] | null;
  files: {
    path: string;
    /** Against what was approved last from this workstation. */
    state: "unknown" | "added" | "changed" | "same" | "removed";
    /** `false`: the project names it, and it is not there. */
    exists: boolean;
    omitted: "binary" | "large" | null;
    /** Of a file that cannot be shown: to compare with the one read elsewhere. */
    sha256: string | null;
    /** Whether `lines` are the changes, or the whole content. */
    compared: boolean;
    lines: DiffLine[];
  }[];
}

export interface Approvals extends Collected<ToApprove> {
  /** What cannot be reviewed, and why. */
  skipped: { environment: string; project: string; workspace: string | null; message: string }[];
}

/** One command as it was shown: its fingerprint says which. */
export type ChosenCommand = Pick<ToApprove, "environment" | "project" | "command" | "fingerprint">;

export interface ApprovalResult {
  approved: ChosenCommand[];
  /** An environment may refuse after another accepted. */
  failed: { environment: string; code: string; message: string }[];
}

/** What the core says needs attention (`spillway-ui-data`). The view only words it. */
export type Issue = {
  /** Notification identifier: environment, kind, object and occurrence. */
  id: string;
  severity: "danger" | "warning";
  environment: string;
  /** The environment has a name: it has a screen. */
  named: boolean;
  /** When the workstation first saw it. */
  since: string;
  read: boolean;
} & (
  | { type: "status"; status: Exclude<EnvironmentStatus, "ok">; reason: string | null; code: string | null }
  | { type: "limit"; used: number; limit: number }
  | { type: "cpu" | "memory"; value: number; threshold: number }
  | { type: "workspace-failed"; slug: string; code: string | null; message: string | null }
  | { type: "workspace-containers"; slug: string }
  | { type: "check"; check: Check["id"]; message: string }
  | { type: "warning"; code: string; message: string }
  | { type: "update"; version: string; message: string | null }
  | { type: "task-failed"; task: string; title: string; error: string | null }
  | { type: "task-approval" | "task-review"; task: string; title: string }
  | { type: "task-publish"; task: string; title: string; project: string }
  | { type: "task-decide"; task: string; title: string; project: string; number: number }
  | { type: "key-revoked"; project: string }
  | { type: "github-rules"; project: string; rules: { name: string; state: "off" | "missing" | "gap" }[] }
  | { type: "commands"; commands: { project: string; command: string }[] }
);

/** What `repo.check` says of a deploy key; `unknown`: GitHub cannot be reached from there. */
export type KeyState = "active" | "revoked" | "unknown";

/** A list that can be old. `observed_at`: null for a current answer, else when it was read. */
export interface Reading<T> {
  items: T[];
  observed_at: string | null;
}

/** A project of every environment, as the core groups them: environments by name. */
export interface ProjectGroup {
  id: string;
  group: string | null;
  clones: { environment: string; repository: Repository }[];
  workspaces: { environment: string; workspace: Workspace }[];
}

/** The shared context of a group on one environment (`group.list`). */
export interface SharedContext {
  /** `<forge>/<owner>/<repo>`. */
  remote: string;
  dir: string;
  cloned: boolean;
  commit: string | null;
  last_fetch: string | null;
  key: { fingerprint: string | null };
}

/** A group as one environment says it (`group.list`). */
export interface Group {
  name: string;
  description: string;
  context: SharedContext | null;
  projects: string[];
  updated_at: string | null;
}

/** What at least one environment says of a group. */
export interface GroupValue {
  description: string;
  /** `<forge>/<owner>/<repo>`. */
  context: string | null;
  environments: string[];
}

/** `outdated`: its `spillway-env` does not know the groups. `unknown`: it never said. */
export type PlaceState = "same" | "different" | "missing" | "outdated" | "unknown";

/** A group of every environment, as the core gathers them. */
export interface KnownGroup {
  name: string;
  /** One: the values of the group. Several: the operator chooses. None: nothing was said. */
  values: GroupValue[];
  /** The `dev` environments, by name. */
  places: { environment: string; state: PlaceState; context: SharedContext | null }[];
}

/** What creating or changing a group asks for. */
export interface GroupValues {
  name: string;
  description: string;
  /** `owner/repo` on GitHub, or `<forge>/<owner>/<repo>`. */
  context: string | null;
  /** Refused when the group exists. */
  create: boolean;
}

/** What one environment did with it. */
export interface GroupSaved {
  environment: string;
  error: { code: string; message: string } | null;
  /** Fingerprint of a key to delete on the forge. */
  removed_key: string | null;
}

/** A deploy key to add on the forge, read-only, before the context can be cloned. */
export interface ContextKey {
  page: string;
  title: string;
  public_key: string;
  fingerprint: string;
}

export type TaskState = "waiting" | "running" | "review" | "done" | "failed";

/** A task of the orchestrator (`task.show`), with the JSON names of `spillway-orchestrator`. */
export interface Task {
  id: string;
  title: string;
  project: string;
  type: string;
  instructions: string;
  level: number;
  agent: string;
  language: string | null;
  lane: string;
  state: TaskState;
  waiting_reason:
    | "approval"
    | "no_environment"
    | "limit"
    | "no_model"
    | "runner"
    | "operator"
    | "environment_unreachable"
    | "reviewer"
    | "publication"
    | null;
  error: string | null;
  model: string | null;
  environment: string;
  branch: string | null;
  workspace: string | null;
  created_at: string;
  started_at: string | null;
  progress: { percent: number; done: string[]; current: string | null };
  log: { at: string; message: string }[];
  result: { files: { path: string; added: number; removed: number }[]; tests: string | null } | null;
  attempts: {
    number: number;
    agent: string;
    model: string;
    level: number;
    tests: string | null;
    outcome: string | null;
  }[];
  pull_request: { number: number; title: string; state: string } | null;
  card: { id: string; title: string; list: string } | null;
  review: { reviewer: string; state: string; remarks: string[]; workspace: string | null } | null;
}

/** A task and the environment of the orchestrator that manages it. */
/** The steps of a publication, in their order. */
export type PublicationStep = "fetch" | "verify" | "push" | "pull_request";

/** Where a publication is, or what stopped it. The output is text of programs, shown as such. */
export interface Publication {
  step: PublicationStep;
  failure: { code: string; subject: string | null; output: string[] } | null;
}

/** What a publication would send; `null` where the core could not tell. */
export interface PublicationRecap {
  repository: string;
  base: string;
  branch: string;
  commit: string;
  commits: number | null;
  files: number | null;
  added: number | null;
  removed: number | null;
  public: boolean | null;
  /** This workstation can check the signature of the version of Spillway the project pins. */
  release_key: boolean;
}

/** The branch of a workspace, against the default branch and GitHub. */
export interface WorkspaceBranch extends PublicationRecap {
  /** The first line of the message of the last commit; empty when not known. */
  subject: string;
  /** Files that no commit holds: they are not sent. `null`: some, their number is not known. */
  uncommitted: number | null;
  /** The commits change a GitHub workflow; `null`: not known. */
  workflows: boolean | null;
  /** GitHub has this commit already; `null`: it cannot be asked. */
  pushed: boolean | null;
}

/** What GitHub has of the branch of a workspace. */
export interface OnGithub {
  branch: boolean;
  /** Of those opened from this branch, the open one, else the last one. */
  pull_request: BranchPullRequest | null;
}

export interface BranchPullRequest {
  number: number;
  title: string;
  state: "draft" | "open" | "merged" | "closed";
  /** Its last commit. */
  commit: string;
}

export interface TrackedTask {
  orchestrator: string;
  task: Task;
}

/** What was gathered from several environments, and those that did not answer. */
export interface Collected<T> {
  items: T[];
  missing: string[];
}

export interface Orchestrator {
  environment: string;
  state: "running" | "stopped" | "unknown";
  since: string | null;
  version: string | null;
  projects: string[];
  /** Those of `projects` that were stopped, alone. */
  stopped: string[];
  /** This application started it: it stops it, and ends with it. */
  own: boolean;
}

/** What moves by itself on this workstation; `null`: it did not say. */
export interface LocalNow {
  workspaces: Workspace[] | null;
  orchestrator: Orchestrator | null;
  tasks: TrackedTask[] | null;
}

export interface Activity {
  type: "task.done" | "task.failed" | "task.review_waiting" | "environment.unreachable";
  at: string;
  environment: string;
  project: string | null;
  task: string | null;
}

/** A line of the journal of attempts (`spillway-log`). */
export type JournalEntry = { id: string; at: string } & (
  | { event: "start"; task: string; project?: string; level: number; model: string; agent: string }
  | { event: "finish"; outcome: string; attempts: number }
  | { event: "review"; verdict: string; reviewer: string }
  | { event: "approve"; task: string; level: number; by: string }
);

/** What this workstation saw change on an environment (`spillway-ui-data`). */
export type Fact =
  | { type: "environment-added" | "environment-removed" | "orchestrator-started" | "orchestrator-stopped" }
  | { type: "environment-status"; status: EnvironmentStatus }
  | { type: "environment-updated"; from: string; to: string }
  | { type: "update-available"; version: string }
  | { type: "repository-trusted" | "repository-untrusted"; repository: string }
  | { type: "workspace-created"; slug: string; project: string; branch: string; by: string }
  | { type: "workspace-state"; slug: string; project: string; branch: string; state: Workspace["state"]; code: string | null }
  | { type: "workspace-removed"; slug: string; project: string; branch: string }
  | { type: "project-added" | "project-removed" | "key-revoked" | "project-assigned" | "project-released"; project: string };

/** A pass of a rule, without what its agent or its run said. */
export type JournalPass = Pick<RulePass, "state" | "result" | "reason" | "duration_seconds" | "task"> & {
  rule: string;
  project: string;
  orchestrator: string;
};

/** A line of the journal, from the one that recorded it. */
export type JournalLine = { environment: string; at: string } & (
  | { entry: JournalEntry }
  | { event: Fact }
  | { pass: JournalPass }
);

/** The notification of something that has ended. */
export type Notice = {
  id: string;
  at: string;
  severity: "danger" | "info" | "ok";
  /** Of a task, the one of its orchestrator. */
  environment: string;
  read: boolean;
} & (
  | { type: "run-failed"; run: string; project: string; label: string; state: "failed" | "timeout" | "disconnected" }
  | { type: "task-done"; task: string; project: string; title: string | null }
  | { type: "pull-request-merged"; task: string; project: string; title: string | null; number: number }
  | { type: "environment-updated"; from: string; to: string }
  | { type: "update-available"; version: string }
);

export interface Journal extends Collected<JournalLine> {
  /** Lines that could not be read, by environment that has some. */
  unreadable: { environment: string; lines: number }[];
}

export interface Configuration {
  thresholds: { cpu: number; memory: number };
  /** By environment name: what it has of its own instead of the global threshold. */
  environment_thresholds: Record<string, { cpu?: number; memory?: number }>;
  /** The `g` then letter shortcuts, which can be turned off (WCAG 2.1.4). */
  shortcuts_enabled: boolean;
  /** The operator key comes from `ssh-agent`: no passphrase is asked. */
  ssh_agent: boolean;
  /** Keys the operator chose, by action: `go:<screen>`, or one of `keys.ts`. */
  shortcuts: Record<string, string>;
  /** `responds` is `null` for a provider that was not tested. */
  providers: {
    provider: string;
    environment: string;
    configured: boolean;
    responds: boolean | null;
    /** The operator's words about it, from the environment's `providers.toml`. */
    quota?: string | null;
    note?: string | null;
  }[];
  /** Environments that did not give their providers. */
  unanswered?: string[];
  welcome: Welcome;
  /** An environment name, or empty: the workstation, and the first environment with room. */
  defaults?: { orchestrator: string; execution: string };
  notifications: Notifications;
  /** The client's own version. */
  version: string;
}

/** What the system is told about (`spillway-ui-data`), the icon and the background. */
export interface Notifications {
  task_done: boolean;
  task_failed: boolean;
  review: boolean;
  approval: boolean;
  /** Commands of a project wait for the approval of the operator. */
  commands: boolean;
  run_failed: boolean;
  threshold: boolean;
  unreachable: boolean;
  pull_request_merged: boolean;
  update: boolean;
  tray: boolean;
  /** Closing the window leaves the application running; needs `tray`. */
  background: boolean;
}

/** `tray`: this desktop shows icons in a notification area. */
export interface Desktop {
  tray: boolean;
  /** Paused from the menu of the icon, until the application ends. */
  paused: boolean;
}

export type WelcomeStep = "environment" | "github" | "project";

/** Where the operator is with the first launch. */
export interface Welcome {
  /** Finished with it: it no longer opens at launch. */
  closed: boolean;
  skipped: WelcomeStep[];
  /** Where it was left: it opens there at the next start. None once finished. */
  step?: WelcomeStep;
}

export type Settings = Pick<
  Configuration,
  "shortcuts_enabled" | "thresholds" | "environment_thresholds" | "shortcuts" | "welcome" | "defaults" | "notifications" | "ssh_agent"
>;

/** What `task.create` takes, and the orchestrator that gets it. */
export interface NewTask {
  orchestrator: string;
  project: string;
  title: string;
  type: string;
  instructions: string;
  level: number;
  agent: string;
  language?: string;
  environment?: string;
  /** The Trello card the task is linked to. */
  card?: { id: string; title: string; list: string };
}

/** What a machine presents before it is added. */
export interface OfferedEnvironment {
  name: string;
  address: string;
  /** Where the address leads, once the `ssh` configuration has completed it. */
  target: { user: string; server: string; port: string };
  fingerprint: string;
  version: string;
  /** Why every action would be refused. */
  blocked: string | null;
}

/** The operator's own GitHub App. */
export interface GithubApp {
  client_id: string | null;
  /** The client id comes from an environment variable, which wins over the saved one. */
  from_variable: boolean;
}

/** An account the app is installed on. */
export interface GithubAccess {
  account: string;
  repositories: number;
  /** Every repository of the account, the next ones included. */
  all: boolean;
  suspended: boolean;
  /** Permissions the app lacks there, in the words of GitHub's API. */
  missing: string[];
  /** Whether it may create repositories; `null`: GitHub does not say. */
  creates: boolean | null;
}

/** The code to type on github.com. The device code stays in the core. */
export interface GithubCode {
  code: string;
  page: string;
  /** Seconds between two polls. */
  interval: number;
}

export interface Deployment {
  /** `owner/repo`. */
  repository: string;
  environment: string;
  next: "adopt" | "key" | "clone" | "workspace" | "done";
}

export interface NewRepository {
  environment: string;
  name: string;
  owner?: string;
  public: boolean;
  /** With the definition its brief gives. */
  brief?: boolean;
}

/** What a person decided of one point. */
export interface BriefDecision {
  value: string;
  later: boolean;
}

/** What a person typed or pasted while describing a project. */
export interface BriefContent {
  /** From 1: the idea, the prompt, the answer, the points, the agents. */
  step: number;
  copied: boolean;
  idea: string;
  answer: string;
  /** By the key of the point. */
  decisions: Record<string, BriefDecision>;
}

/** A creation set aside: nothing exists on GitHub yet. */
export interface PausedBrief {
  repository: string;
  environment: string;
  public: boolean;
  step: number;
}

export interface BriefPoint {
  /** The pointer of the field, or `?` and the question. */
  key: string;
  kind: "list" | "command" | "text" | "question";
  /** The words of the model. */
  question: string | null;
}

/** A brief, and what the core draws from what was typed. */
export interface BriefReading extends BriefContent {
  repository: string;
  creation: PausedBrief | null;
  /** The definition is to be written. Else only its points are to be decided. */
  whole: boolean;
  /** `false`: a text that seems to hold a secret was not kept. */
  kept: boolean;
  /** The lines of the idea that seem to hold a secret. */
  suspicious: number[];
  prompt: string;
  problems: { severity: "error" | "warning"; code: string; line?: number; pointer: string; message: string; hint: string }[];
  /** The message to send back to the model. */
  correction: string | null;
  defined: boolean;
  points: BriefPoint[];
  refused: { key: string; why: "unfinished_quote" | "shell_syntax" | "not_valid" | "secret_suspected" | "gone" }[];
  left: number;
  agents: ProjectAgents["agents"];
  /** Declared, never run. */
  commands: { key: string; words: string[] }[];
}

/** A pull request opened by Spillway that waits for a review. */
export interface PullRequest {
  number: number;
  title: string;
  url: string;
}

/** Where the definition of a repository stands on its default branch. */
export interface DefinitionStatus {
  defined: boolean;
  left: number;
  pending: PullRequest | null;
}

/** What a deployment needs, in the order it is looked at. */
export type Preflight = "tools" | "release" | "git" | "permission" | "environment";

/** `unsure`: good as far as can be known before trying; `not_needed`: the repository has Spillway. */
export type Passed = "good" | "unsure" | "not_needed";

/** The repository to create, or an existing one. */
export type Wanted = { repository: string } | { name: string; owner?: string };

/** An account a repository can be created for. */
export interface Owner {
  account: string;
  organization: boolean;
}

/** A page of GitHub: the core knows its address. */
export type GithubPage = "deploy-key" | "ssh-key" | "installations" | "permissions" | "new-app" | "device" | "apps";

/** A deployment recorded and ready for its next step: nothing of it was run by the call. */
export interface DeploymentReady extends Deployment {
  notes: string[];
}

/** What one step left. */
export interface DeploymentStep extends Deployment {
  /** The deploy key to add by hand on GitHub: the step is then still the next one. */
  key: { title: string; public_key: string; fingerprint: string; old_fingerprint: string | null } | null;
  /** The URL of the first workspace, once the last step is done. */
  url: string | null;
  /** The fields to decide before a workspace can start: the last step was passed for them. */
  undecided: string[];
  notes: string[];
}

/** Where a project that was just deployed went. */
export interface Assigned {
  /** The environment of its orchestrator; `null`: the workstation has none, and no other was chosen. */
  orchestrator: string | null;
  /** It managed a project of this name before. */
  already: boolean;
}

/** A page of the repositories the GitHub App has access to. */
export interface GithubRepositories {
  repositories: {
    /** `owner/repo`. */
    repository: string;
    private: boolean;
    /** Whether it has `.spillway/`; `null`: GitHub did not say. */
    spillway: boolean | null;
  }[];
  more: boolean;
  /** `false`: the app is installed on no account. */
  installed: boolean;
}

/** What starts a rule (`.spillway/rules.toml`). */
export type RuleTrigger =
  | { event: "push"; branches: string[] }
  | { event: "pull-request" }
  | { event: "schedule"; at: string; days: Day[]; timezone: string };
export type Day = "mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun";

/** The one thing a rule launches. */
export type RuleAction =
  | { kind: "agent"; agent: string; level: number; instructions: string }
  | { kind: "run"; argv: string[] };

export interface RulePlace {
  name: string;
  enabled: boolean;
  since: string | null;
  /** Why it cannot be enabled there. */
  reason: string | null;
}

/** One time a rule was started, or should have been. */
export interface RulePass {
  id: string;
  environment: string;
  event:
    | { kind: "push"; branch: string; before: string | null }
    | { kind: "pull-request"; number: number }
    | { kind: "schedule"; at: string };
  commit: string | null;
  at: string;
  started_at: string | null;
  finished_at: string | null;
  state: "queued" | "running" | "ended";
  result: "done" | "failed" | "skipped" | null;
  duration_seconds: number | null;
  /** A stable word for how it ended. */
  reason: string | null;
  note: string | null;
  task: string | null;
}

export interface Rule {
  project: string;
  name: string;
  title: string;
  trigger: RuleTrigger;
  action: RuleAction;
  scheduled: boolean;
  next_at: string | null;
  /** The role of the environments it runs on. */
  role: "dev" | "runner";
  /** Whether the project has its agent active; `null` for a run. */
  agent_active: boolean | null;
  environments: RulePlace[];
  last_pass: RulePass | null;
  pass_count: number;
}

/** `rule.list` for one project of an orchestrator. */
export interface ProjectRules {
  orchestrator: string;
  project: string;
  checked_at: string | null;
  /** Why the rules could not be read since. */
  error: string | null;
  problems: string[];
  rules: Rule[];
}

export interface ProjectAgents {
  /** The branch the definition was read on. */
  base: string | null;
  /** `false`: the project has no definition, nothing is turned off. */
  defined: boolean;
  /** How agent sessions are isolated. `unknown`: not a mode this version knows. */
  mode: "standard" | "sandbox" | "container" | "unknown";
  agents: { key: string; kind: "agent"; active: boolean; reason: string }[];
}

/** What the default branch on GitHub says of the agents, and the changes that wait for a review. */
export interface AgentSettings {
  agents: {
    key: string;
    active: boolean;
    /** What Spillway deduces when the project says nothing, and why. */
    automatic: boolean;
    why: string;
    /** The project adds instructions to it. */
    customised: boolean;
  }[];
  /** Its definitions are still in `.claude/agents/`, where an earlier Spillway put them. */
  former: boolean;
  /** Of the list of the active agents. */
  pending: PullRequest | null;
  /** Of the instructions, by agent. */
  pending_texts: Record<string, PullRequest>;
}

export interface AgentTexts {
  /** Of the pinned version: never edited. `null`: the default branch does not have it. */
  provided: string | null;
  provided_path: string;
  /** Of the project; `null`: none. */
  project: string | null;
  project_path: string;
  /** The project keeps it where it is not changed from here. */
  elsewhere: boolean;
}

export type Isolation = "standard" | "sandbox" | "container";

/** A pull request that changes the mode of the agents and waits for a review. */
export interface ModeChange {
  number: number;
  title: string;
  url: string;
}

/** One repository on the page of an environment: cloned there, trusted there, or both. */
export interface TrustedRepository {
  /** `github.com/owner/repo`. */
  repository: string;
  /** Its clone; `null`: trusted, and not on the environment. */
  project: string | null;
  trusted: boolean;
  /** At its base branch; `null`: not known. */
  mode: Isolation | "unknown" | null;
}

/** `trusted_repositories`: which agents may run without isolation on an environment. */
export interface Trust {
  /** Why the environment cannot use its list: nothing is trusted then. */
  problem: string | null;
  repositories: TrustedRepository[];
}

/** `agent_mode`: how the default branch on GitHub isolates the agents. */
export interface AgentMode {
  repository: string;
  isolation: Isolation;
  image: string | null;
  /** `container` cannot be asked for without giving an image. */
  needs_image: boolean;
  /** The project declares `workspace.up`, which is not run for isolated agents. */
  has_up_command: boolean;
  pending: ModeChange | null;
  /** The modes this version can provide. */
  modes: Isolation[];
}

/** `model_matrix`: the workstation's `routing.toml`, the models in the order of the pick. */
/** The providers of one environment, as its `providers.toml` says them (`provider.show`). */
export interface ProviderSettings {
  file: string;
  /** The operator's own file; otherwise root changes it. */
  editable: boolean;
  /** Whom the agents run as there: a key must be readable by it. */
  account: string | null;
  egress_file: string;
  /** Why the list of the domains cannot be used. */
  egress_problem: string | null;
  /** What the isolated agents may reach, every provider together. */
  domains: string[];
  keys_folder: string;
  providers: DescribedProvider[];
  /** Of the programs asked for, those that are there: installed, declared or not. */
  found: { name: string; path: string }[];
}

export interface DescribedProvider {
  provider: string;
  command: string[];
  test: string[] | null;
  /** By identifier of the matrix, the name the tool gives the model. */
  models: Record<string, string>;
  quota: string | null;
  note: string | null;
  container: (ProviderContainer & { program_found: boolean; /** `null`: it needs none. */ key_readable: boolean | null }) | null;
}

/** For the sandbox and the containers, which see neither the programs nor the logins of the account. */
export interface ProviderContainer {
  program: string;
  command: string[];
  /** The variable that gives the agent the content of `key_file`. */
  key: string | null;
  key_file: string | null;
}

export interface WantedProvider extends Omit<DescribedProvider, "container"> {
  container: ProviderContainer | null;
  /** Added to those the environment already allows. */
  domains: string[];
}

/** What is written, or would be. */
export interface ProviderChange {
  written: boolean;
  file: string;
  /** The lines of the provider, in TOML. */
  section: string;
  egress_file: string;
  domains_added: string[];
  /** The whole new text of `egress_file`; `null`: it does not change. */
  egress: string | null;
}

export interface ModelMatrix {
  levels: { number: number; meaning: string }[];
  models: {
    level: number;
    lane: "agent" | "single";
    id: string;
    provider: string;
    access: "free" | "subscription";
    validation: boolean;
    private_code: boolean;
  }[];
  /** Every other project is private. */
  public_projects: string[];
  level_5_projects: string[];
  level_5_agents: string[];
  /** Why the file cannot be used; with no level and no problem, there is none. */
  problem: string | null;
}

/**
 * `ok`: active, as expected; `gap`: active, but different; `off`: there, not enforced; `extra`: on
 * GitHub, not in the definition.
 */
export type RulesetState = "ok" | "gap" | "off" | "missing" | "extra";

/** One thing that is compared; `null`: the ruleset is not on that side. */
export interface RulesetPoint {
  /** In the words of the definition; `others`: what it has no word for. */
  field: string;
  expected: RulesetValue;
  actual: RulesetValue;
  same: boolean;
}
export type RulesetValue = string | number | boolean | string[] | null;

/** A ruleset of GitHub against what the project expects. */
export interface Ruleset {
  name: string;
  state: RulesetState;
  target: string;
  covers: string[];
  /** Its number on GitHub; `null`: it is not there. */
  id: number | null;
  /** Set by the organisation. */
  inherited: boolean;
  points: RulesetPoint[];
}

/** What GitHub said of a repository, and when. What is expected comes from its default branch. */
export interface RepositorySettings {
  observed_at: string;
  /** The app is installed on it. */
  access: boolean;
  private: boolean;
  default_branch: { expected: string | null; actual: string };
  definition: "read" | "missing" | "invalid";
  /** Unless `read`, `rules` is empty and proves nothing. */
  rulesets: "read" | "not-in-plan" | "refused";
  /** The project expects at least one ruleset. */
  declared: boolean;
  rules: Ruleset[];
}

/** Why a job cannot be required. */
export type JobReason = "variable" | "not-on-pull-requests" | "some-pull-requests" | "twice" | "elsewhere" | "name";

/** The two reviews of a project, and the jobs of its CI, on the default branch. */
export interface RequiredReviews {
  current: { code: string; security: string };
  /** The names required when the project gives none. */
  defaults: { code: string; security: string };
  /** `reason: null`: it can be required. */
  jobs: { name: string; files: string[]; reason: JobReason | null }[];
  /** Files whose jobs are not in the list. */
  unread: string[];
  /** A change that waits for its review. */
  pending: PullRequest | null;
  /** What it asks for; `null`: nothing waits, or it cannot be read. */
  asked: { code: string; security: string } | null;
}

/** A page of a repository on GitHub: the core knows its address. */
export type RepositoryPage = "settings" | "rules" | "access" | { rule: number } | { pull: number };
