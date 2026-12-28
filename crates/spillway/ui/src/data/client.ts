import derived from "./derived.json";
import fake from "./fake.json";
import settings from "./github.json";
import reviews from "./reviews.json";
import { CommandFailure } from "../failure";
import { atLeast, isAtWork, isShared, managedName } from "../model";
import { identityOf } from "../trust";
import { fakeBriefs, type FakeDefinition } from "./fake-brief";
import type {
  Activity,
  AgentMode,
  AgentSettings,
  AgentTexts,
  Assigned,
  BranchPullRequest,
  Isolation,
  ModeChange,
  ApprovalResult,
  Approvals,
  BriefContent,
  BriefReading,
  ChosenCommand,
  Collected,
  Configuration,
  DefinitionStatus,
  Desktop,
  ContainerUsage,
  ContextKey,
  Deployment,
  DeploymentReady,
  DeploymentStep,
  EnvironmentSnapshot,
  GithubAccess,
  GithubApp,
  GithubCode,
  GithubPage,
  GithubRepositories,
  GroupSaved,
  GroupValues,
  History,
  IdentityStatus,
  Issue,
  Journal,
  JournalLine,
  KeyState,
  KnownGroup,
  LocalNow,
  LogEntry,
  ModelMatrix,
  NewRepository,
  NewTask,
  NewWorkspace,
  Notice,
  OfferedEnvironment,
  OnGithub,
  Orchestrator,
  Owner,
  Passed,
  PausedBrief,
  Preflight,
  ProjectAgents,
  ProjectGroup,
  DescribedProvider,
  ProviderChange,
  ProviderSettings,
  WantedProvider,
  ProjectRules,
  Publication,
  PublicationRecap,
  Reading,
  Role,
  RepositoryPage,
  RepositorySettings,
  PullRequest,
  RequiredReviews,
  Route,
  RulePass,
  Run,
  Settings,
  Task,
  TaskState,
  ToApprove,
  TrackedTask,
  Trust,
  Wanted,
  Workspace,
  WorkspaceBranch,
  Worktree,
} from "./types";

/**
 * Where the view gets its data. The view never reaches SSH or the database: in the
 * application, an implementation will call the Rust core. A call for an environment that
 * cannot be reached fails, except for runs and worktrees, which answer with what was read
 * last and when.
 */
export interface DataClient {
  listEnvironments(): Promise<EnvironmentSnapshot[]>;
  /** What needs attention, computed by the core, the most severe first. */
  attention(): Promise<Issue[]>;
  /** What has ended since the environments were first read, the newest first. */
  notices(): Promise<Collected<Notice>>;
  /** The projects of every environment, grouped by the core. */
  projects(): Promise<ProjectGroup[]>;
  /** The groups of every environment, merged by the core. */
  groups(): Promise<KnownGroup[]>;
  /** The orchestrator processes, one per environment that hosts one. */
  orchestrators(): Promise<Orchestrator[]>;
  /** That of this workstation, which runs until the application quits. */
  startOrchestrator(): Promise<void>;
  /** Only one that this application started. */
  stopOrchestrator(): Promise<void>;
  /** `task.list` and `task.show` of every orchestrator that answers. */
  tasks(): Promise<Collected<TrackedTask>>;
  /**
   * The workspaces, the orchestrator and the tasks of this workstation alone: cheap, no connection
   * is opened. `null`: it does not answer, or was not read yet.
   */
  localNow(): Promise<LocalNow | null>;
  /** `event.list`, newest first. */
  activity(): Promise<Collected<Activity>>;
  /** The attempts, what the workstation observed and the passes of the rules, newest first. */
  journal(): Promise<Journal>;
  configuration(): Promise<Configuration>;
  /** `rule.list` of every orchestrator that answers. */
  rules(): Promise<Collected<ProjectRules>>;
  /** `project.review` of every environment that answers: what waits, with the files it covers. */
  approvals(): Promise<Approvals>;
  /** `rule.runs`: the passes of a rule, the last first. */
  ruleRuns(orchestrator: string, project: string, rule: string): Promise<RulePass[]>;
  /** The agents of the catalogue for the definition on a clone's base branch. */
  projectAgents(environment: string, project: string): Promise<ProjectAgents>;
  agentMode(repository: string): Promise<AgentMode>;
  agentSettings(repository: string): Promise<AgentSettings>;
  /** Opens a pull request that writes only what changes; `null`: the default branch already says so. */
  changeAgents(repository: string, active: Record<string, boolean>): Promise<PullRequest | null>;
  agentTexts(repository: string, agent: string): Promise<AgentTexts>;
  /**
   * Opens a pull request on what the project adds to the agent; without `content`, it is deleted.
   * Refused when it is no longer what was `read`.
   */
  changeAgentText(repository: string, agent: string, read: string | null, content: string | null): Promise<PullRequest | null>;
  /** Opens a pull request; `null`: the default branch already says so. */
  changeAgentMode(repository: string, isolation: Isolation, image: string | null): Promise<ModeChange | null>;
  /** What is not given is kept. */
  saveConfiguration(change: Partial<Settings>): Promise<Configuration>;
  /** `provider.check` with `test: true`: the providers' own test commands run, or one's only. */
  testProviders(provider?: string): Promise<Configuration>;
  /** `provider.show`; `lookFor`: programs to find there, never run. */
  providerSettings(environment: string, lookFor: string[]): Promise<ProviderSettings>;
  /** `provider.set`. Without `write`, only says what would be written: a remote environment allows no more. */
  saveProvider(environment: string, wanted: WantedProvider, write: boolean): Promise<ProviderChange>;
  /** `provider.set-key`, on a local environment only. The key is never read back. */
  saveProviderKey(environment: string, provider: string, key: string): Promise<void>;
  /** `provider.remove`, with the key that Spillway wrote for it. */
  removeProvider(environment: string, provider: string): Promise<void>;
  /** The matrix of the workstation's `routing.toml`. */
  modelMatrix(): Promise<ModelMatrix>;
  /** The newest stable release published; `null`: none is. */
  latestRelease(): Promise<string | null>;
  /**
   * `environment.request-update`, only to a newer stable version. The environment verifies the
   * release before it replaces anything. `true` when it has not applied it yet.
   */
  requestUpdate(environment: string, version: string): Promise<boolean>;
  /** What the desktop the application runs on allows. */
  desktop(): Promise<Desktop>;
  /** Shows an alert of the system, whatever the settings. */
  testNotification(): Promise<void>;
  /** Quits the application. `stop`: its orchestrator and the agents at work here first; when one cannot be, it stays. */
  quit(stop: boolean): Promise<void>;
  /** Says that the question asked before quitting is shown: without it, the application quits. */
  quitShown(): Promise<void>;
  // Actions. Each answers once done and fails with the code of the refusal. None is possible on
  // an environment that cannot be reached.
  /** `workspace.up`: a new workspace, or one started again. Answers with its slug. */
  startWorkspace(workspace: NewWorkspace): Promise<string>;
  /** The URL the environment gives now, in the browser of the workstation. */
  openWorkspace(environment: string, slug: string): Promise<void>;
  /** `worktree.remove`, never with `force`. */
  removeWorktree(environment: string, path: string): Promise<void>;
  /** `repo.check` of one clone, asked now. */
  /** `environment.request-limit`; `true` when the environment has not applied it yet. */
  requestLimit(environment: string, key: "max_workspaces" | "max_runs", value: number): Promise<boolean>;
  checkKey(environment: string, project: string): Promise<KeyState>;
  /** `repo.prepare` of a clone: what to add on GitHub when its key was taken off. */
  showKey(environment: string, project: string): Promise<{ title: string; public_key: string }>;
  /** Read on GitHub now, and kept by the core. Nothing is ever written there. */
  repositorySettings(repository: string): Promise<RepositorySettings>;
  /** The last reading of each repository, by `owner/repo`; GitHub is not asked. */
  knownSettings(): Promise<Record<string, RepositorySettings>>;
  /** Writes the files GitHub imports, one per ruleset, among the downloads. Their names. */
  writeRuleFiles(repository: string, rules: string[]): Promise<string[]>;
  /** In the browser. */
  openRepositoryPage(repository: string, page: RepositoryPage): Promise<void>;
  /** The jobs of the CI, read on GitHub now, and the two the project requires. */
  requiredReviews(repository: string): Promise<RequiredReviews>;
  /** Opens a pull request that requires these two jobs. */
  changeReviews(repository: string, code: string, security: string): Promise<PullRequest>;
  /** `repo.move` everywhere the project is cloned, or nowhere; `null`: no group. */
  regroupProject(project: string, group: string | null): Promise<void>;
  /** `route.remove`. */
  removeRoute(environment: string, address: string): Promise<void>;
  /** `route.list` with `probe`, for the route of this host. */
  probeRoute(environment: string, host: string): Promise<Route>;
  /** As `spillway env rm`: nothing is erased on the machine. */
  removeEnvironment(name: string): Promise<void>;
  /** `workspace.down`, never with `force`. */
  workspaceDown(environment: string, slug: string): Promise<void>;
  /** Refused unless GitHub and the environment, asked again, say that all of its work is merged. */
  workspaceDownMerged(environment: string, slug: string): Promise<void>;
  /** `environment.check`. */
  checkEnvironment(environment: string): Promise<void>;
  /** `environment.request-roles`; `true` when the environment has not applied it yet. */
  requestRoles(environment: string, roles: Role[]): Promise<boolean>;
  /** `environment.request-runner`, `null` to run here; `true` when not applied yet. */
  requestRunner(environment: string, runner: string | null): Promise<boolean>;
  /** `identity.status`: what is set. No address is ever read. */
  identityStatus(environment: string): Promise<IdentityStatus>;
  /** `identity.setup`: both addresses, written on the environment. */
  setUpIdentity(environment: string, github: string, gitlab: string): Promise<IdentityStatus>;
  stopTask(orchestrator: string, task: string): Promise<void>;
  retryTask(orchestrator: string, task: string): Promise<void>;
  /**
   * By `<environment>/<slug>`, asked of GitHub at most once a minute unless `fresh`; `null`: it is
   * not linked or does not answer.
   */
  workspacesOnGithub(fresh: boolean): Promise<Record<string, OnGithub> | null>;
  /** What a pull request of the branch of a workspace would hold. */
  workspaceBranch(environment: string, slug: string): Promise<WorkspaceBranch>;
  /** Sends `commit` and opens its pull request, or finds the one that is open. Its number. */
  publishWorkspace(environment: string, slug: string, title: string, commit: string): Promise<number>;
  /** As `publication`, for a workspace. */
  workspacePublication(environment: string, slug: string): Promise<Publication | null>;
  /** What publishing a reviewed task would send. */
  publicationRecap(orchestrator: string, task: string): Promise<PublicationRecap>;
  /** From this workstation to GitHub. Answers at the end, with the number of the pull request. */
  publishTask(orchestrator: string, task: string, title: string, commit: string): Promise<number>;
  /** The publication at work, or what stopped the last one; `null`: neither. */
  publication(orchestrator: string, task: string): Promise<Publication | null>;
  /** What became of the pull request, asked of GitHub now. */
  syncTask(orchestrator: string, task: string): Promise<{ number: number; state: "open" | "merged" | "closed" }>;
  /** The pull request was closed without merge, and the work is done all the same. */
  finishTask(orchestrator: string, task: string): Promise<void>;
  /** Tests, then both reviews, on what the branch holds now. */
  reviewTaskAgain(orchestrator: string, task: string): Promise<void>;
  /**
   * `task.approve`. On a remote orchestrator it needs the operator key and `repository`
   * (`owner/name`), the one shown to the operator.
   */
  approveTask(
    orchestrator: string,
    task: string,
    approval?: { repository: string; passphrase?: string },
  ): Promise<void>;
  /** `task.lower-level`: the other answer to a task that waits for the highest level. */
  lowerTaskLevel(orchestrator: string, task: string, level: number): Promise<void>;
  /** `task.create`. Answers with the identifier of the task. */
  createTask(task: NewTask): Promise<string>;
  /**
   * `rule.enable`, on one environment of the project. On a remote orchestrator, turning a rule on
   * needs the operator key: `passphrase` opens it, unless `ssh-agent` holds it.
   */
  enableRule(
    orchestrator: string,
    project: string,
    rule: string,
    environment: string,
    enabled: boolean,
    passphrase?: string,
  ): Promise<void>;
  /**
   * `project.approve`, of what `approvals` gave last and nothing else. `passphrase` opens the
   * operator key for this batch, unless it is all on the workstation or `ssh-agent` holds the key.
   */
  approve(commands: ChosenCommand[], passphrase?: string): Promise<ApprovalResult>;
  /** `trust.list` of an environment, beside its clones. */
  trustedRepositories(environment: string): Promise<Trust>;
  /**
   * `trust.add` or `trust.remove`. On a remote environment it needs the operator key:
   * `passphrase` opens it, unless `ssh-agent` holds it.
   */
  changeTrust(environment: string, repository: string, trusted: boolean, passphrase?: string): Promise<void>;
  /** Export on `from`, import and assign on `to`, release on `from`. */
  moveProject(project: string, from: string, to: string): Promise<void>;
  /** `project.stop`: refused while tasks are at work, unless `stopTasks`. */
  stopProject(orchestrator: string, project: string, stopTasks: boolean): Promise<void>;
  startProject(orchestrator: string, project: string): Promise<void>;
  /** `group.set` on every `dev` environment that answers; the others are named. */
  saveGroup(values: GroupValues): Promise<GroupSaved[]>;
  /**
   * `repo.prepare` then `group.sync`, of the context shown. The key to add first, when the forge
   * does not accept it.
   */
  syncGroup(environment: string, group: string, context: string): Promise<ContextKey | null>;
  /** `read: false` takes the marks off. */
  markRead(ids: string[], read?: boolean): Promise<void>;
  // Setting up (`specs/spec-ui-data.md`).
  /** The test of the connection to a new environment: nothing is kept. */
  probeEnvironment(name: string, address: string): Promise<OfferedEnvironment>;
  /** Pins the key with this fingerprint, the one the operator confirmed, and no other. */
  addEnvironment(name: string, address: string, fingerprint: string): Promise<OfferedEnvironment>;
  /** The linked account, or `null`. The token is never given to the view. */
  githubStatus(): Promise<string | null>;
  githubApp(): Promise<GithubApp>;
  /** A page of the online documentation, in the browser; `part` is one of its headings. */
  openDocumentation(language: "en" | "fr", page: string, part: string | null): Promise<void>;
  /** Saves the client id once GitHub knows the app and lets it link. */
  checkGithubApp(clientId: string): Promise<GithubApp>;
  /** Where the app is installed. */
  githubAccess(): Promise<GithubAccess[]>;
  startGithubLink(): Promise<GithubCode>;
  /** `null` while GitHub waits for the code. */
  pollGithubLink(): Promise<string | null>;
  /** Erases the tokens on this workstation; deploy keys and repositories stay. */
  unlinkGithub(): Promise<void>;
  /** `page` starts at 1. */
  githubRepositories(page: number): Promise<GithubRepositories>;
  /** The linked account first, then the organisations the app is installed on. */
  githubOwners(): Promise<Owner[]>;
  /** In the browser; `repository` goes with `deploy-key`. */
  openGithubPage(page: GithubPage, repository?: string): Promise<void>;
  /** Makes this workstation know the host keys GitHub publishes. */
  trustGithub(): Promise<void>;
  /** The public SSH key of this account, or `null`. */
  workstationKey(): Promise<string | null>;
  /**
   * Creates the SSH key of this account, and gives its public half. Without a passphrase, every
   * program of the account can use it. An existing file is never replaced.
   */
  createWorkstationKey(passphrase?: string): Promise<string>;
  /** Opens the key GitHub waits for: its passphrase is kept in memory until the application ends. */
  openWorkstationKey(passphrase: string): Promise<void>;
  /** Writes the public key that is missing next to a private key, and gives it. */
  recoverWorkstationKey(passphrase?: string): Promise<string>;
  /** Looks at one thing a deployment needs, without changing anything. Rejects when it is missing. */
  checkProject(check: Preflight, environment: string, wanted: Wanted): Promise<Passed>;
  /** Installs `spillway-project` for this account, from the release of this version. */
  installProjectTool(): Promise<void>;
  deployments(): Promise<Deployment[]>;
  /** A new repository, then its deployment, ready for its first step. */
  createProject(repository: NewRepository): Promise<DeploymentReady>;
  /** The deployment of an existing repository, or the one that stopped. */
  deployProject(environment: string, repository: string): Promise<DeploymentReady>;
  /** Runs the next step, and that one only: after a failure, it is retried alone. */
  stepDeployment(environment: string, repository: string): Promise<DeploymentStep>;
  /** Once deployed: gives the project to the orchestrator chosen for new ones. */
  assignProject(environment: string, repository: string): Promise<Assigned>;
  /** Takes a deployment off the list: what its steps did stays. */
  abandonDeployment(environment: string, repository: string): Promise<void>;
  /** The creations set aside before anything exists on GitHub. */
  briefs(): Promise<PausedBrief[]>;
  /** Describes a project before its repository is created, or goes on where it was left. */
  startBrief(repository: string, environment: string, isPublic: boolean): Promise<BriefReading>;
  /** Goes on with a brief, or starts one for a repository that exists. */
  openBrief(repository: string): Promise<BriefReading>;
  /** Keeps what was typed on this workstation, but a secret, and tells what follows from it. */
  saveBrief(repository: string, content: BriefContent): Promise<BriefReading>;
  dropBrief(repository: string): Promise<void>;
  /** Opens the pull request that writes the definition, or completes it. */
  proposeBrief(repository: string): Promise<PullRequest>;
  projectDefinition(repository: string): Promise<DefinitionStatus>;
  /** `environment.history`, cached in memory by the core. */
  history(environment: string, from: string, to: string, step: number): Promise<History>;
  /** `run.list`, asked to a runner. */
  listRuns(environment: string): Promise<Reading<Run>>;
  /** `worktree.list`. */
  listWorktrees(environment: string): Promise<Reading<Worktree>>;
  /** `route.list`, without probing. */
  listRoutes(environment: string): Promise<Route[]>;
  /** `workspace.stats`. */
  containers(environment: string, slug: string): Promise<ContainerUsage[]>;
  /** `workspace.logs`, its default of 200 lines. */
  logs(environment: string, slug: string): Promise<LogEntry[]>;
}

export interface FakeData {
  environments: EnvironmentSnapshot[];
  /** What the core computes from `environments`: a Rust test keeps them in step. */
  attention: Issue[];
  notices: Notice[];
  projects: ProjectGroup[];
  groups: KnownGroup[];
  orchestrators: Orchestrator[];
  tasks: TrackedTask[];
  activity: Activity[];
  journal: JournalLine[];
  configuration: Configuration;
  rules: ProjectRules[];
  approvals: ToApprove[];
  /** By `<project>/<rule>`. */
  rule_runs: Record<string, RulePass[]>;
  /** Trusted repositories, by environment. */
  trust: Record<string, string[]>;
  /** By project. */
  agents: Record<string, ProjectAgents>;
  /** By `<environment>/<slug>`: what differs from the made-up branch. */
  branches: Record<string, Partial<WorkspaceBranch>>;
  /** By `<environment>/<slug>`. */
  on_github: Record<string, OnGithub> | null;
  runs: Record<string, Run[]>;
  worktrees: Record<string, Worktree[]>;
  routes: Record<string, Route[]>;
  /** By workspace slug. */
  containers: Record<string, ContainerUsage[]>;
  logs: Record<string, LogEntry[]>;
  /** The account linked to GitHub. */
  github: string | null;
  githubApp: GithubApp;
  /** What is wrong with the keychain, which a link needs. */
  keychain: "missing" | "unavailable" | null;
  latestRelease: string | null;
  matrix: ModelMatrix;
  /** Where the app is installed; a page of GitHub that is opened installs it when nowhere. */
  access: GithubAccess[];
  /** By `owner/repo`; a page of GitHub that is opened corrects what it is about. */
  settings: Record<string, RepositorySettings>;
  /** By `owner/repo`: what differs from what the project's clones and agents say. */
  modes: Record<string, Partial<AgentMode>>;
  /** By agent: what differs from the usual text. */
  agentTexts: Record<string, Partial<AgentTexts>>;
  /** The definitions of the agents are where an earlier Spillway put them. */
  formerAgents: boolean;
  /** By `owner/repo`; without one, the CI has no job. */
  reviews: Record<string, Omit<RequiredReviews, "defaults" | "asked">>;
  /** The providers as their files say them, by environment; the others are made up from `configuration`. */
  described: Record<string, DescribedProvider[]>;
  /** The programs installed, by environment. */
  installed: Record<string, { name: string; path: string }[]>;
  /** The checks before a deployment that fail: the code of each, and its subject. */
  refused: Partial<Record<Preflight, [code: string, subject?: string]>>;
  /** By repository, when it is not complete. */
  definitions: Record<string, FakeDefinition>;
}

const installed: GithubAccess = {
  account: "octo-example",
  repositories: 4,
  all: false,
  suspended: false,
  missing: [],
  creates: true,
};

const defaults = {
  ...fake,
  ...derived,
  modes: {},
  agentTexts: {},
  formerAgents: false,
  githubApp: { client_id: "Iv1.example", from_variable: false },
  keychain: null,
  latestRelease: "0.2.0",
  matrix: {
    levels: [1, 2, 3, 4, 5].map((number) => ({ number, meaning: ["trivial", "standard", "complex", "hard", "critical"][number - 1] })),
    models: [
      ...[
        [1, "example-provider/small@1", "free", true],
        [2, "example-provider/medium-free@1", "free", false],
        [2, "other-provider/medium@1", "subscription", true],
        [3, "other-provider/large-3@1", "subscription", true],
        [4, "example-provider/xlarge@1", "free", true],
        [5, "top-provider/top@1", "subscription", true],
      ].map(([level, id, access, private_code]) => ({
        level,
        lane: "agent",
        id,
        provider: (id as string).split("/")[0],
        access,
        validation: level === 5,
        private_code,
      })),
      { level: 1, lane: "single", id: "other-provider/large@1", provider: "other-provider", access: "subscription", validation: false, private_code: true },
    ],
    public_projects: ["demo-site"],
    level_5_projects: ["demo-lib"],
    level_5_agents: ["project-lead", "review-release"],
    problem: null,
  },
  access: [installed],
  described: {},
  installed: { local: [{ name: "~/.local/bin/claude", path: "/home/me/.local/bin/claude" }] },
  settings,
  reviews,
  refused: {},
  definitions: {
    "acme/demo-api": {
      tree: {
        schema_version: 1,
        project: { name: "demo-api", surfaces: ["service"] },
        languages: ["Rust"],
        tests: { e2e: { tool: "to-be-decided", command: "to-be-decided" } },
      },
      pending: null,
    },
  },
} as unknown as FakeData;

/** The lines of a provider, as the environment writes them. */
function sectionOf({ provider, models, container, ...own }: Omit<WantedProvider, "domains">): string {
  const table = (path: string, values: object) => {
    const lines = Object.entries(values).filter(([, value]) => value !== null);
    const key = (name: string) => (/^[\w-]+$/.test(name) ? name : JSON.stringify(name));
    return [`[${path}]`, ...lines.map(([name, value]) => `${key(name)} = ${JSON.stringify(value)}`)].join("\n") + "\n";
  };
  const at = `providers.${provider}`;
  const parts = [table(at, own)];
  if (Object.keys(models).length) parts.push(table(`${at}.models`, models));
  if (container) parts.push(table(`${at}.container`, container));
  return parts.join("\n");
}

/** A made-up curve that ends on the last sample, with one gap. */
function curve(end: EnvironmentSnapshot, from: string, to: string, step: number): History {
  const stats = end.stats!;
  const points: History["points"] = [];
  const first = Date.parse(from);
  const count = Math.floor((Date.parse(to) - first) / (step * 1000));
  for (let i = 0; i <= count; i++) {
    if (i === Math.floor(count / 3)) continue;
    const wave = Math.round(Math.sin((count - i) * 0.9) * 6);
    const cpu = Math.min(100, Math.max(0, stats.cpu_percent + wave));
    const memory = Math.max(0, stats.mem_used_bytes + wave * 2 ** 24);
    points.push({
      time: new Date(first + i * step * 1000).toISOString(),
      cpu_percent_mean: cpu,
      cpu_percent_max: cpu,
      mem_used_bytes_mean: memory,
      mem_used_bytes_max: memory,
    });
  }
  return { from, to, step, points };
}

const MADE_UP_KEY = "ssh-ed25519 AAAAmade-up-workstation";

const FAKE_STEP_MS = 60;
/** What the title of a pull request makes go wrong here: the screens of each stop can be looked at. */
export const publicationStops: Record<string, Publication> = {
  moved: { step: "verify", failure: { code: "publication_moved", subject: null, output: ["the branch moved"] } },
  check: {
    step: "push",
    failure: {
      code: "publication_check_failed",
      subject: null,
      output: ["error: .spillway/agents/fixer.md: managed_file_modified", "check failed: 1 problem."],
    },
  },
  version: {
    step: "push",
    failure: {
      code: "publication_check_unavailable",
      subject: null,
      output: ["error: cannot download Spillway 0.2.0 [network_error]"],
    },
  },
  outdated: { step: "fetch", failure: { code: "publication_outdated", subject: null, output: ["another commit"] } },
  locked: {
    step: "push",
    failure: { code: "git_key_locked", subject: "/home/me/.ssh/id_ed25519", output: ["its passphrase is needed"] },
  },
  offline: { step: "push", failure: { code: "github_unreachable", subject: null, output: ["cannot reach GitHub"] } },
  forbidden: {
    step: "pull_request",
    failure: { code: "github_forbidden", subject: null, output: ["GitHub answered 403: Resource not accessible"] },
  },
};

/**
 * Fake data. A Rust test checks that it still matches the contract types. The start of a branch
 * named `*slow*`, or of a workspace that failed, takes `stepMs` per step; that of a branch named
 * `*broken*` fails at its containers.
 */
export function fakeClient(data: Partial<FakeData> = {}, stepMs = 2500): DataClient {
  // A copy: the actions change it.
  const all = structuredClone({ ...defaults, ...data });
  const { environments, runs, worktrees, routes, containers, logs } = all;
  const read = new Set<string>();
  let account = all.github ?? null;
  let hasKey = false;
  /** To see the passphrase asked at a push: the key is locked for this repository, until it is opened. */
  let locked: string | null = "acme/demo-lib";
  function pushTo(repository: string): void {
    if (repository === locked) throw new CommandFailure("git_key_locked", "", "/home/me/.ssh/id_ed25519");
  }
  const app = all.githubApp;
  /** Polls left before the code is taken as typed; `null`: no link started. */
  let polls: number | null = null;
  const deployments: Deployment[] = [];
  const briefs = fakeBriefs(all.definitions, () => account !== null);
  /** `<environment>/<repository>` of the contexts whose key was shown once. */
  const contextKeys = new Set<string>();

  /** As the core: a new name, and an address that is no option of `ssh`. */
  function offered(name: string, address: string): OfferedEnvironment {
    const part = "[A-Za-z0-9_.][A-Za-z0-9_.-]*";
    const refuse = (code: string, detail = "") => {
      throw new CommandFailure(code, detail);
    };
    if (name === "local" || !/^[a-z0-9][a-z0-9-]*$/.test(name)) refuse("invalid_request");
    if (!new RegExp(`^(${part}@)?${part}$`).test(address)) refuse("invalid_request");
    if (environments.some((e) => e.name === name)) refuse("name_taken");
    const [user, server] = address.includes("@") ? address.split("@") : ["agent", address];
    // The name of the server chooses how the test ends.
    const ends: Record<string, [code: string, detail: string]> = {
      unreachable: ["unreachable", "ssh: connect to host unreachable port 22: Connection timed out"],
      unknown: ["server_unknown", "ssh: Could not resolve hostname unknown"],
      refused: ["ssh_key_refused", "Permission denied (publickey)."],
      empty: ["spillway_env_missing", "ended with status 127 and no result: spillway-env: command not found"],
      legacy: ["legacy_spillway_env", "[spillway-env] ERROR: unknown command: version (up, down, ls, stats)"],
    };
    const end = ends[server!];
    if (end) refuse(...end);
    const old = server === "outdated";
    return {
      name,
      address,
      target: { user: user!, server: `${server}.example.com`, port: "22" },
      fingerprint: `SHA256:made-up-fingerprint-of-${name}`,
      version: old ? "9.0.0" : "0.1.0",
      blocked: old ? "incompatible: update the spillway client" : null,
    };
  }

  const find = (environment: string, repository: string) =>
    deployments.find((d) => d.repository === repository && d.environment === environment);
  /** Deployments whose key was shown, and those whose clone already failed once. */
  const shownKeys = new Set<Deployment>();
  const failedOnce = new Set<Deployment>();

  function begin(environment: string, repository: string): DeploymentReady {
    reachable(environment);
    if (!account) throw new Error("not linked to GitHub");
    if (!/^[^/\s]+\/[^/\s]+$/.test(repository)) throw new Error("invalid_request");
    let found = find(environment, repository);
    if (!found) deployments.push((found = { repository, environment, next: "adopt" }));
    if (found.next === "done") found.next = "adopt";
    return { ...found, notes: [] };
  }

  /**
   * The key is to be added the first time; the clone of a repository named `*flaky*` fails once,
   * and one named `*undecided*` has no start command yet.
   */
  function step(environment: string, repository: string): DeploymentStep {
    reachable(environment);
    const found = find(environment, repository);
    if (!found || found.next === "done") throw new Error("invalid_request");
    const done: DeploymentStep = { ...found, key: null, url: null, undecided: [], notes: [] };
    if (found.next === "adopt") {
      done.notes = ["adopting Spillway 0.1.0"];
      found.next = "key";
    } else if (found.next === "key") {
      if (shownKeys.has(found)) found.next = "clone";
      else {
        shownKeys.add(found);
        done.key = { title: `spillway ${environment}`, public_key: "ssh-ed25519 AAAAmade-up", fingerprint: "SHA256:made-up-deploy-key", old_fingerprint: null };
      }
    } else if (found.next === "clone") {
      if (repository.includes("flaky") && !failedOnce.has(found)) {
        failedOnce.add(found);
        throw new Error("cannot clone (failed)");
      }
      found.next = "workspace";
    } else if (repository.includes("undecided")) {
      done.undecided = ["workspace.up"];
      found.next = "done";
    } else {
      done.url = `https://${repository.split("/")[1]}-first-workspace.dev.example.com`;
      found.next = "done";
    }
    return { ...done, next: found.next };
  }

  /** Remotes whose deploy key was added again. */
  const added = new Set<string>();
  /** What was read on GitHub, by repository. */
  const known: Record<string, RepositorySettings> = {};

  function onGithub(repository: string): RepositorySettings {
    if (!account) throw new CommandFailure("github_not_linked");
    const found = all.settings[repository];
    if (!found) throw new CommandFailure("no_access");
    return found;
  }

  /** The changes of mode asked for, by repository. */
  const requested = new Map<string, ModeChange>();
  function modeOf(repository: string): AgentMode {
    if (!account) throw new CommandFailure("github_not_linked");
    const project = all.projects.find((p) => p.clones.some((c) => c.repository.remote === `github/${repository}`));
    if (!project) throw new CommandFailure("definition_missing");
    const said = all.agents[project.id]?.mode;
    // A mode this version does not know makes the definition refused.
    if (said === "unknown") throw new CommandFailure("definition_refused");
    const isolation = said ?? "standard";
    const image = isolation === "container" ? `registry.example.com/agent:1@sha256:${"ab".repeat(32)}` : null;
    return {
      repository,
      isolation,
      image,
      needs_image: image === null,
      has_up_command: project.clones.some((c) => c.repository.has_up_command),
      pending: requested.get(repository) ?? null,
      modes: ["standard", "sandbox", "container"],
      ...all.modes[repository],
    };
  }

  const agentRequests = new Map<string, Pick<AgentSettings, "pending" | "pending_texts">>();
  const waitingOn = (repository: string) => {
    if (!agentRequests.has(repository)) agentRequests.set(repository, { pending: null, pending_texts: {} });
    return agentRequests.get(repository)!;
  };
  const overlays: Record<string, string> = {
    "acme/demo-site dev-front": "- Look for a component in `src/ui/` before writing a new one.\n- Every text goes in `src/i18n/fr.json`, never in a component.\n- Dates are shown in the time zone of the visitor.",
  };
  let lastRequest = 50;
  const askFor = (repository: string, title: string): PullRequest => {
    pushTo(repository);
    const number = ++lastRequest;
    return { number, title, url: `https://github.com/${repository}/pull/${number}` };
  };
  function agentsOf(repository: string): AgentSettings {
    if (!account) throw new CommandFailure("github_not_linked");
    const project = all.projects.find((p) => p.clones.some((c) => c.repository.remote === `github/${repository}`));
    const found = project && all.agents[project.id];
    if (!found?.defined) throw new CommandFailure("definition_missing");
    return {
      agents: found.agents.map(({ key, active, reason }) => ({
        key,
        active,
        automatic: reason.startsWith("override") ? !active : active,
        why: reason.startsWith("override") ? "project.remote is declared" : reason,
        customised: `${repository} ${key}` in overlays,
      })),
      former: all.formerAgents,
      ...structuredClone(waitingOn(repository)),
    };
  }

  /** What the pull requests opened here ask for. */
  const askedReviews: Record<string, RequiredReviews["asked"]> = {};

  function reviewsOf(repository: string) {
    onGithub(repository);
    const defaults = { code: "spillway/review-code", security: "spillway/review-security" };
    const found = (all.reviews[repository] ??= { current: defaults, jobs: [], unread: [], pending: null });
    return { found, defaults };
  }

  /** As if the operator had corrected what the page is about. */
  function correct(found: RepositorySettings, page: Exclude<RepositoryPage, { pull: number }>): void {
    if (page === "access") found.access = true;
    else if (page === "settings") found.default_branch.actual = found.default_branch.expected ?? found.default_branch.actual;
    else {
      for (const rule of found.rules) {
        if (rule.state === "extra" || (page !== "rules" && page.rule !== rule.id)) continue;
        rule.id ??= 900;
        rule.state = "ok";
        for (const point of rule.points) Object.assign(point, { actual: point.expected, same: true });
      }
    }
  }

  /** What the core says of the last readings. */
  function rulesToFix(): Issue[] {
    return all.projects.flatMap((project): Issue[] => {
      const remote = project.clones[0]?.repository.remote.replace(/^github\//, "") ?? "";
      const rules = (known[remote]?.rules ?? []).flatMap(({ name, state }) =>
        state === "ok" || state === "extra" ? [] : [{ name, state }],
      );
      if (rules.length === 0) return [];
      const severity = rules.some((r) => r.state !== "gap") ? "danger" : "warning";
      const since = "2026-12-26T08:05:00Z";
      const id = `github/github-rules/${project.id}/${since}`;
      return [{ id, severity, environment: "github", named: false, since, read: false, type: "github-rules", project: project.id, rules }];
    });
  }

  const trusts = (name: string, repository: string) => (all.trust[name] ?? []).includes(repository);
  /** What each environment then says of its clones. */
  function judge(): void {
    const clones = [
      ...environments.flatMap((e) => (e.repositories ?? []).map((repository) => ({ environment: e.name!, repository }))),
      ...all.projects.flatMap((p) => p.clones),
    ];
    for (const { environment, repository } of clones) {
      const where = environments.find((e) => e.name === environment);
      const required = where && isShared(where) ? "top_level" : "never";
      repository.isolation_required = trusts(environment, identityOf(repository)) ? required : "always";
    }
  }
  judge();
  function trustOf(name: string): Trust {
    const clones = (reachable(name).repositories ?? []).map((r) => {
      const repository = identityOf(r);
      const mode = all.agents[r.project]?.mode ?? ("standard" as const);
      return { repository, project: r.project, trusted: trusts(name, repository), mode };
    });
    const absent = (all.trust[name] ?? []).filter((t) => !clones.some((c) => c.repository === t));
    return {
      problem: null,
      repositories: [...clones, ...absent.map((repository) => ({ repository, project: null, trusted: true, mode: null }))],
    };
  }

  /** What the isolated agents may reach, by environment. */
  const domains: Record<string, string[]> = {};
  const providersFolder = (local: boolean) => (local ? "/home/me/.config/spillway" : "/etc/spillway");
  function describedOn(name: string): DescribedProvider[] {
    return (all.described[name] ??= all.configuration.providers
      .filter((p) => p.environment === name)
      .map(({ provider, quota, note }) => ({
        provider,
        command: ["example-agent", "--model", "{model}"],
        test: ["example-agent", "status"],
        models: {},
        quota: quota ?? null,
        note: note ?? null,
        container: null,
      })));
  }

  function reachable(name: string): EnvironmentSnapshot {
    const found = environments.find((e) => e.name === name);
    if (found?.status !== "ok") throw new Error(`cannot reach ${name}`);
    return found;
  }

  /** What a silent environment said last, when something is held. */
  function reading<T>(name: string, lists: Record<string, T[]>): Reading<T> {
    const found = environments.find((e) => e.name === name);
    if (found?.status === "ok") return { items: lists[name] ?? [], observed_at: null };
    const items = lists[name];
    if (!items || !found?.last_contact) throw new Error(`cannot reach ${name}`);
    return { items, observed_at: found.last_contact };
  }

  async function answer<T>(value: () => T): Promise<T> {
    return structuredClone(value());
  }

  /** As [`answer`], without the copy: the fake goes on changing what it returns. */
  async function answerHeld<T>(value: () => T): Promise<T> {
    return value();
  }

  let configuration = structuredClone(all.configuration);
  const silent = () => environments.filter((e) => e.status !== "ok" && e.name !== null);
  /** What the answering environments hold; the others are named. */
  function collected<T>(items: T[], from: (item: T) => string): Collected<T> {
    const missing = silent().map((e) => e.name!);
    return { items: items.filter((i) => !missing.includes(from(i))), missing };
  }

  const thresholdOf = (environment: string, measure: "cpu" | "memory") =>
    configuration.environment_thresholds[environment]?.[measure] ?? configuration.thresholds[measure];

  /** The operator key: the passphrase `wrong` does not open it. */
  function unlock(passphrase: string | undefined): void {
    if (configuration.ssh_agent) return;
    if (!passphrase) throw new CommandFailure("passphrase_required");
    if (passphrase === "wrong") throw new CommandFailure("passphrase_refused");
  }

  /** Whether what the fake core computed still holds after the actions. */
  function holds(issue: Issue): boolean {
    const environment = environments.find((e) => e.name === issue.environment);
    if (issue.type === "workspace-failed" || issue.type === "workspace-containers") {
      return environment?.workspaces?.some((w) => w.slug === issue.slug) ?? false;
    }
    if (issue.type === "task-failed" || issue.type === "task-approval" || issue.type === "task-review") {
      const state = { "task-failed": "failed", "task-approval": "waiting", "task-review": "review" }[issue.type];
      return all.tasks.some(
        (t) => t.orchestrator === issue.environment && t.task.id === issue.task && t.task.state === state,
      );
    }
    if (issue.type === "task-publish" || issue.type === "task-decide") {
      const task = all.tasks.find((t) => t.orchestrator === issue.environment && t.task.id === issue.task)?.task;
      const wanted = issue.type === "task-publish" ? undefined : "closed";
      return task?.waiting_reason === "publication" && task.pull_request?.state === wanted;
    }
    if (issue.type === "commands") return !!environment?.approvals?.length;
    if (issue.type === "cpu" || issue.type === "memory") {
      return issue.value >= thresholdOf(issue.environment, issue.type);
    }
    return true;
  }

  /** An orchestrator that answers and runs: what changes something needs it. */
  function orchestrator(name: string) {
    reachable(name);
    const found = all.orchestrators.find((o) => o.environment === name);
    if (found?.state !== "running") throw new Error("unreachable");
    return found;
  }

  async function act(name: string, change: (environment: EnvironmentSnapshot) => void): Promise<void> {
    change(reachable(name));
  }

  const publications = new Map<string, Publication>();
  function taskOf(orchestrator: string, id: string): Task {
    const found = all.tasks.find((t) => t.orchestrator === orchestrator && t.task.id === id);
    if (!found) throw new CommandFailure("unknown_task");
    return found.task;
  }

  function changeTask(orchestrator: string, id: string, from: TaskState[], change: Partial<Task>) {
    return act(orchestrator, () => {
      const found = all.tasks.find((t) => t.orchestrator === orchestrator && t.task.id === id);
      if (!found) throw new Error("unknown_task");
      if (!from.includes(found.task.state)) throw new Error("invalid_state");
      Object.assign(found.task, change);
    });
  }

  /** The pull requests opened from a workspace. */
  const opened = new Map<string, BranchPullRequest>();
  async function publishing(key: string, title: string): Promise<void> {
    const stop = publicationStops[title];
    for (const step of ["fetch", "verify", "push", "pull_request"] as const) {
      publications.set(key, { step, failure: null });
      await new Promise((next) => setTimeout(next, FAKE_STEP_MS));
      if (stop?.step === step) {
        publications.set(key, stop);
        throw new CommandFailure(stop.failure!.code, stop.failure!.output.join(" "));
      }
    }
    publications.delete(key);
  }

  function branchOf(environment: string, slug: string): WorkspaceBranch {
    const workspace = reachable(environment).workspaces?.find((w) => w.slug === slug);
    if (!workspace) throw new CommandFailure("unknown_workspace");
    const tree = worktrees[environment]?.find((t) => t.workspace === slug);
    return {
      repository: `acme/${workspace.project.split("/").pop()}`,
      base: "main",
      branch: workspace.branch,
      commit: "8d31e7c2".repeat(5),
      subject: "Refuse an expired session at sign-in",
      commits: 3,
      files: 4,
      added: 58,
      removed: 9,
      public: false,
      release_key: true,
      uncommitted: tree?.dirty_files ?? 0,
      workflows: false,
      pushed: tree?.ahead === 0,
      ...all.branches?.[`${environment}/${slug}`],
    };
  }

  /** Whether each environment has its Git identity; the addresses are not kept. */
  const identities = new Map<string, IdentityStatus>();
  function identity(name: string): IdentityStatus {
    const info = reachable(name).info;
    return (
      identities.get(name) ?? {
        operator_set: info?.operator_set ?? false,
        use_config_only: true,
        emails: { github: true, gitlab: info?.kind === "local" },
      }
    );
  }

  const settings: Pick<DataClient, "requestRoles" | "requestRunner" | "identityStatus" | "setUpIdentity"> = {
    requestRoles: (name, roles) =>
      answer(() => {
        const environment = reachable(name);
        const info = environment.info;
        if (!info) throw new CommandFailure("unreachable");
        if (roles.length === 0) throw new CommandFailure("invalid_request");
        if (!roles.includes("dev") && environment.workspaces?.length) throw new CommandFailure("invalid_request");
        if (info.kind !== "local") return true;
        const sensei: Role[] = info.roles?.includes("sensei") ? ["sensei"] : [];
        environment.info = { ...info, roles: [...sensei, ...roles] };
        return false;
      }),
    requestRunner: (name, runner) =>
      answer(() => {
        const environment = reachable(name);
        const info = environment.info;
        if (!info) throw new CommandFailure("unreachable");
        if (runner !== null && runner !== info.name && runner !== info.runner) throw new CommandFailure("update_refused");
        if (info.kind !== "local") return true;
        environment.info = { ...info, runner };
        return false;
      }),
    identityStatus: (name) => answer(() => identity(name)),
    setUpIdentity: (name, github, gitlab) =>
      answer(() => {
        const status: IdentityStatus = {
          operator_set: identity(name).operator_set,
          use_config_only: true,
          emails: { github: github !== "", gitlab: gitlab !== "" },
        };
        identities.set(name, status);
        return status;
      }),
  };

  const wait = () => new Promise((done) => setTimeout(done, stepMs));

  /** `up`, step by step, for the branches that ask for it and after a failure; else at once. */
  async function start(found: Workspace): Promise<string> {
    const broken = found.branch.includes("broken");
    if (broken || found.branch.includes("slow") || found.state === "failed") {
      for (const step of ["worktree", "containers", "route"] as const) {
        Object.assign(found, { state: "starting", step, error: null });
        await wait();
        if (broken && step === "containers") {
          const message = "the project's up command failed with status 1";
          Object.assign(found, { state: "failed", error: { code: "hook_failed", message } });
          throw new Error(`${message} (hook_failed)`);
        }
      }
    }
    Object.assign(found, { state: "running", step: null, error: null });
    return found.slug;
  }

  const branchesOnGithub = (): Record<string, OnGithub> | null => {
    if (all.on_github !== undefined) return all.on_github;
    const listed = environments.flatMap(({ name, workspaces }) => (workspaces ?? []).map(({ slug }) => ({ name: name!, slug })));
    const merged = { number: 12, title: "Export the list", state: "merged", commit: "4f2c9ab0".repeat(5) } as const;
    return Object.fromEntries(
      listed.map(({ name, slug }) => {
        const ahead = worktrees[name]?.find((t) => t.workspace === slug)?.ahead ?? null;
        const pull_request = opened.get(`${name}/${slug}`) ?? (slug === "demo-site-feat-export" ? merged : null);
        return [`${name}/${slug}`, { branch: pull_request?.state === "open" || ahead !== null, pull_request }];
      }),
    );
  };
  const workspaceDown = (name: string, slug: string) =>
    act(name, (environment) => {
      const worktree = worktrees[name]?.find((t) => t.workspace === slug);
      if (worktree && worktree.dirty_files !== 0) throw new CommandFailure("worktree_dirty");
      const left = environment.workspaces?.filter((w) => w.slug !== slug);
      if (!left || left.length === environment.workspaces!.length) throw new Error("unknown_workspace");
      environment.workspaces = left;
      all.projects = all.projects.map((p) => ({
        ...p,
        workspaces: p.workspaces.filter((w) => w.environment !== name || w.workspace.slug !== slug),
      }));
    });
  return {
    ...settings,
    startWorkspace: async ({ environment: name, project, branch }) => {
      const found = await answerHeld(() => {
        const known = reachable(name).workspaces?.find((w) => w.project === project && w.branch === branch);
        if (!known) throw new Error("unknown_workspace");
        return known;
      });
      return start(found);
    },
    openWorkspace: (name, slug) =>
      answer(() => {
        const found = reachable(name).workspaces?.find((w) => w.slug === slug);
        if (!found) throw new Error("unknown_workspace");
        if (!found.url) throw new Error("no_url");
      }),
    removeWorktree: (name, path) =>
      act(name, () => {
        const found = worktrees[name]?.find((t) => t.path === path);
        if (!found) throw new Error("unknown_worktree");
        if (found.main || found.workspace !== null) throw new Error("worktree_in_use");
        if (found.dirty_files !== 0) throw new CommandFailure("worktree_dirty");
        worktrees[name] = worktrees[name]!.filter((t) => t !== found);
      }),
    latestRelease: () => answer(() => all.latestRelease),
    requestUpdate: (name, version) =>
      answer(() => {
        const environment = reachable(name);
        const info = environment.info;
        if (!info || !environment.version) throw new Error("unreachable");
        if (atLeast(environment.version, version) !== false) throw new Error("update_refused");
        if (info.kind !== "local") {
          info.update = { version, state: "pending", message: null };
          return true;
        }
        environment.version = info.version = version;
        info.update = { version, state: "done", message: null };
        return false;
      }),
    requestLimit: (name, key, value) =>
      answer(() => {
        const environment = reachable(name);
        const info = environment.info;
        if (!info) throw new Error("unreachable");
        // The workstation applies it at once; a remote one leaves it to its service.
        if (info.kind !== "local") {
          const ceiling = key === "max_runs" ? info.limits.runs_ceiling : info.limits.ceiling;
          if (ceiling !== null && value > ceiling) throw new Error("limit_above_ceiling");
          return true;
        }
        if (key === "max_workspaces" && value < (environment.workspaces?.length ?? 0)) {
          throw new Error("invalid_request");
        }
        environment.info = { ...info, limits: { ...info.limits, [key]: value } };
        return false;
      }),
    // The key of a repository named `*revoked*` was taken off GitHub.
    checkKey: (name, project) =>
      answer((): KeyState => {
        const found = reachable(name).repositories?.find((r) => r.project === project);
        if (!found) throw new Error("unknown_repo");
        return found.remote.includes("revoked") && !added.has(found.remote) ? "revoked" : "active";
      }),
    showKey: (name, project) =>
      answer(() => {
        if (!reachable(name).repositories?.some((r) => r.project === project)) throw new Error("invalid_request");
        return { title: `spillway ${name}`, public_key: "ssh-ed25519 AAAAmade-up" };
      }),
    repositorySettings: (repository) =>
      answer(() => {
        const read = { ...onGithub(repository), observed_at: new Date().toISOString() };
        return (known[repository] = structuredClone(read));
      }),
    knownSettings: () => answer(() => known),
    writeRuleFiles: (repository, names) =>
      answer(() => {
        const { rules } = onGithub(repository);
        if (!names.length || !names.every((n) => rules.some((r) => r.name === n))) throw new CommandFailure("invalid_request");
        return names.map((n) => `spillway-${repository.split("/")[1]}-${n.toLowerCase().replace(/[^a-z0-9]+/g, "-")}.json`);
      }),
    // A pull request is only looked at: merging it is not the fake's to play.
    openRepositoryPage: (repository, page) =>
      answer(() => {
        if (typeof page === "object" && "pull" in page) return;
        correct(onGithub(repository), page);
      }),
    agentMode: (repository) => answer(() => modeOf(repository)),
    agentSettings: (repository) => answer(() => agentsOf(repository)),
    changeAgents: (repository) =>
      answer(() => (waitingOn(repository).pending = askFor(repository, "chore: choose the active agents"))),
    agentTexts: (repository, agent) =>
      answer(() => ({
        provided: `---\nname: spillway-${agent}\ntools: Read, Grep, Glob\n---\n\nFollow \`.spillway/agent-instructions.md\`, then this definition.\n\n## Limits\n\n- Stay within the brief. Report what else you noticed instead of changing it.\n`,
        provided_path: `.spillway/agents/${agent}.md`,
        project: overlays[`${repository} ${agent}`] ?? null,
        project_path: `.spillway/overlays/${agent}.md`,
        elsewhere: false,
        ...all.agentTexts[agent],
      })),
    changeAgentText: (repository, agent) =>
      answer(() => (waitingOn(repository).pending_texts[agent] = askFor(repository, `chore: instructions of ${agent}`))),
    changeAgentMode: (repository, isolation, image) =>
      answer(() => {
        const current = modeOf(repository);
        if (isolation === current.isolation && image === null) return null;
        if (current.pending) throw new CommandFailure("change_pending", "", `#${current.pending.number}`);
        if (isolation === "container" && current.needs_image && image === null) throw new CommandFailure("definition_refused");
        pushTo(repository);
        const change = {
          number: 40 + requested.size,
          title: `chore: run the agents (${isolation})`,
          url: `https://github.com/${repository}/pull/${40 + requested.size}`,
        };
        requested.set(repository, change);
        return change;
      }),
    requiredReviews: (repository) =>
      answer(() => {
        const { found, defaults } = reviewsOf(repository);
        return structuredClone({ ...found, defaults, asked: askedReviews[repository] ?? null });
      }),
    changeReviews: (repository, code, security) =>
      answer(() => {
        const { found } = reviewsOf(repository);
        if (found.pending) throw new CommandFailure("change_pending", "", `#${found.pending.number}`);
        const eligible = (name: string) => found.jobs.some((job) => job.name === name && job.reason === null);
        if (!eligible(code) || !eligible(security)) throw new CommandFailure("review_job_refused");
        pushTo(repository);
        found.pending = { number: 43, title: "chore: choose the two required reviews", url: `https://github.com/${repository}/pull/43` };
        askedReviews[repository] = { code, security };
        return found.pending;
      }),
    regroupProject: (id, group) =>
      answer(() => {
        const found = all.projects.find((p) => p.id === id);
        if (!found) throw new CommandFailure("invalid_request");
        if (found.workspaces.length) throw new CommandFailure("repo_in_use");
        const managing = all.orchestrators.find((o) => managedName(o, id));
        if (managing) throw new CommandFailure("project_managed", "", managing.environment);
        const moved = [group, id.slice(id.lastIndexOf("/") + 1)].filter((part) => part !== null).join("/");
        Object.assign(found, { id: moved, group });
        for (const { repository } of found.clones) repository.project = moved;
        for (const one of environments.flatMap((e) => e.repositories ?? [])) if (one.project === id) one.project = moved;
      }),
    removeRoute: (name, address) =>
      act(name, () => {
        const found = routes[name]?.find((r) => r.host === address);
        if (!found) throw new Error("invalid_request");
        if (found.workspace !== null) throw new Error("route_in_use");
        routes[name] = routes[name]!.filter((r) => r !== found);
      }),
    probeRoute: (name, host) =>
      answer(() => {
        const environment = reachable(name);
        const found = routes[name]?.find((r) => r.host === host);
        if (!found) throw new Error("invalid_request");
        const up = environment.workspaces?.some(
          (w) => w.slug === found.workspace && w.state === "running",
        );
        return { ...found, status: up ? 200 : 502, responds: up ?? false };
      }),
    removeEnvironment: (name) =>
      answer(() => {
        if (name === "local") throw new Error("invalid_request");
        const at = environments.findIndex((e) => e.name === name);
        if (at < 0) throw new Error("unknown_environment");
        environments.splice(at, 1);
      }),
    workspaceDown,
    workspaceDownMerged: async (name, slug) => {
      if (branchesOnGithub()?.[`${name}/${slug}`]?.pull_request?.state !== "merged") throw new CommandFailure("not_merged");
      if (worktrees[name]?.find((t) => t.workspace === slug)?.ahead) throw new CommandFailure("not_all_merged");
      return workspaceDown(name, slug);
    },
    checkEnvironment: (name) => act(name, () => {}),
    stopTask: (orchestrator, task) =>
      changeTask(orchestrator, task, ["waiting", "running", "review"], {
        state: "failed",
        waiting_reason: null,
        error: "stopped",
      }),
    retryTask: (orchestrator, task) =>
      changeTask(orchestrator, task, ["failed"], { state: "waiting", error: null }),
    publicationRecap: (orchestrator, task) =>
      answer(() => ({
        repository: "acme/demo-site",
        base: "main",
        branch: taskOf(orchestrator, task).branch ?? "",
        commit: "4f2c9ab0".repeat(5),
        commits: 3,
        files: 2,
        added: 86,
        removed: 12,
        public: true,
        release_key: true,
      })),
    publishTask: async (orchestrator, id, title) => {
      const task = taskOf(orchestrator, id);
      const key = `${orchestrator}/${id}`;
      await publishing(key, title);
      task.pull_request = { number: 42, title, state: "open" };
      return 42;
    },
    workspacesOnGithub: () => answer(branchesOnGithub),
    workspaceBranch: (environment, slug) => answer(() => branchOf(environment, slug)),
    publishWorkspace: async (environment, slug, title) => {
      const key = `${environment}/${slug}`;
      const { commit } = branchOf(environment, slug);
      await publishing(`workspace ${key}`, title);
      opened.set(key, { number: 43, title, state: "open", commit });
      for (const tree of worktrees[environment] ?? []) if (tree.workspace === slug) tree.ahead = 0;
      if (all.on_github) all.on_github = { ...all.on_github, [key]: { branch: true, pull_request: opened.get(key)! } };
      return 43;
    },
    workspacePublication: (environment, slug) =>
      answer(() => publications.get(`workspace ${environment}/${slug}`) ?? null),
    publication: (orchestrator, task) => answer(() => publications.get(`${orchestrator}/${task}`) ?? null),
    syncTask: (orchestrator, id) =>
      answer(() => {
        const { number, state } = taskOf(orchestrator, id).pull_request ?? {};
        if (number === undefined) throw new CommandFailure("invalid_state");
        return { number, state: state as "open" };
      }),
    finishTask: (orchestrator, task) =>
      changeTask(orchestrator, task, ["review"], { state: "done", waiting_reason: null }),
    reviewTaskAgain: async (orchestrator, task) => {
      await changeTask(orchestrator, task, ["review"], { waiting_reason: "reviewer", review: null });
      publications.delete(`${orchestrator}/${task}`);
    },
    approveTask: (orchestrator, task, approval) =>
      act(orchestrator, () => {
        const found = all.tasks.find((t) => t.orchestrator === orchestrator && t.task.id === task);
        if (orchestrator === "local") {
          if (found?.task.state !== "waiting") throw new Error("invalid_state");
          found.task.waiting_reason = null;
          return;
        }
        // Recorded for the orchestrator, which looks at it within a minute: the task still waits.
        if (!approval?.repository) throw new CommandFailure("invalid_request");
        unlock(approval.passphrase);
      }),
    lowerTaskLevel: (orchestrator, task, level) =>
      changeTask(orchestrator, task, ["waiting"], { level, waiting_reason: null }),
    createTask: ({ orchestrator: on, ...given }) =>
      answer(() => {
        if (!orchestrator(on).projects.includes(given.project)) {
          throw new Error("project_not_assigned");
        }
        const id = `t-${all.tasks.length + 1}`;
        const task: Task = {
          id,
          language: null,
          environment: "automatic",
          card: null,
          ...given,
          lane: "agent",
          state: "waiting",
          // The top level of the matrix waits for the operator.
          waiting_reason: given.level >= 5 ? "approval" : null,
          error: null,
          model: null,
          branch: null,
          workspace: null,
          created_at: new Date().toISOString(),
          started_at: null,
          progress: { percent: 0, done: [], current: null },
          log: [],
          result: null,
          attempts: [],
          pull_request: null,
          review: null,
        };
        all.tasks.push({ orchestrator: on, task });
        return id;
      }),
    moveProject: (project, from, to) =>
      answer(() => {
        const old = orchestrator(from);
        const next = orchestrator(to);
        if (!old.projects.includes(project)) throw new Error("project_not_assigned");
        if (next.projects.includes(project)) throw new Error("project_already_assigned");
        old.projects = old.projects.filter((p) => p !== project);
        old.stopped = old.stopped.filter((p) => p !== project);
        next.projects = [...next.projects, project].sort();
        for (const tracked of all.tasks) {
          if (tracked.orchestrator !== from || tracked.task.project !== project) continue;
          tracked.orchestrator = to;
          // Its session is stopped: it waits again.
          if (tracked.task.state === "running") tracked.task.state = "waiting";
        }
      }),
    stopProject: (on, project, stopTasks) =>
      answer(() => {
        const found = orchestrator(on);
        if (!found.projects.includes(project)) throw new Error("project_not_assigned");
        const busy = all.tasks.filter(
          (t) => t.orchestrator === on && t.task.project === project && isAtWork(t.task),
        );
        if (busy.length && !stopTasks) throw new Error("tasks_running");
        for (const { task } of busy) {
          if (task.state === "running") task.state = "waiting";
          for (const attempt of task.attempts) attempt.outcome ??= "error";
          if (task.review?.state === "running") task.review.state = "no_verdict";
        }
        if (!found.stopped.includes(project)) found.stopped.push(project);
      }),
    startProject: (on, project) =>
      answer(() => {
        const found = orchestrator(on);
        if (!found.projects.includes(project)) throw new Error("project_not_assigned");
        found.stopped = found.stopped.filter((p) => p !== project);
      }),
    approvals: () =>
      answer(() => ({ ...collected(all.approvals, (a) => a.environment), skipped: [] })),
    approve: (commands, passphrase) =>
      answer(() => {
        const shown = commands.map((c) =>
          all.approvals.find((a) => a.environment === c.environment && a.fingerprint === c.fingerprint),
        );
        if (!shown.length || shown.includes(undefined)) throw new CommandFailure("review_changed");
        if (commands.some((c) => c.environment !== "local")) unlock(passphrase);
        all.approvals = all.approvals.filter((a) => !shown.includes(a));
        for (const { environment, fingerprint } of commands) {
          const found = reachable(environment);
          found.approvals = found.approvals?.filter((a) => a.fingerprint !== fingerprint) ?? null;
        }
        return { approved: commands, failed: [] };
      }),
    enableRule: (on, project, rule, environment, enabled, passphrase) =>
      answer(() => {
        if (enabled && on !== "local") unlock(passphrase);
        if (!orchestrator(on).projects.includes(project)) throw new Error("project_not_assigned");
        const found = all.rules
          .find((p) => p.orchestrator === on && p.project === project)
          ?.rules.find((r) => r.name === rule);
        const place = found?.environments.find((e) => e.name === environment);
        if (!place) throw new Error("invalid_request");
        if (enabled && place.reason) throw new Error("invalid_state");
        Object.assign(place, { enabled, since: enabled ? new Date().toISOString() : null });
      }),
    trustedRepositories: (name) => answer(() => trustOf(name)),
    changeTrust: (name, repository, trusted, passphrase) =>
      answer(() => {
        if (reachable(name).address !== null) unlock(passphrase);
        const others = (all.trust[name] ?? []).filter((t) => t !== repository);
        all.trust[name] = trusted ? [...others, repository] : others;
        judge();
      }),
    rules: () => answer(() => collected(all.rules, (r) => r.orchestrator)),
    ruleRuns: (on, project, rule) =>
      answer(() => (reachable(on), all.rule_runs[`${project}/${rule}`] ?? [])),
    projectAgents: (name, project) =>
      answer(() => {
        reachable(name);
        const found = all.agents[project];
        if (!found) throw new Error("unknown_repo");
        return found;
      }),
    modelMatrix: () => answer(() => all.matrix),
    testProviders: (provider) =>
      answer(() => {
        for (const one of configuration.providers) {
          const on = environments.find((e) => e.name === one.environment);
          if (on?.status !== "ok") continue;
          one.responds = provider === undefined || one.provider === provider ? one.configured : null;
        }
        return configuration;
      }),
    providerSettings: (name, lookFor) =>
      answer(() => {
        const editable = reachable(name).address === null;
        const folder = providersFolder(editable);
        const found = (all.installed[name] ?? []).filter((one) => lookFor.includes(one.name));
        return {
          file: `${folder}/providers.toml`,
          editable,
          account: editable ? "me" : "agent",
          egress_file: `${folder}/egress.toml`,
          egress_problem: null,
          domains: domains[name] ?? [],
          keys_folder: `${folder}/keys`,
          providers: describedOn(name),
          found,
        };
      }),
    // A provider named `refused` is one the environment does not take.
    saveProvider: (name, { domains: more, container, ...wanted }, write) =>
      answer(() => {
        const editable = reachable(name).address === null;
        if (write && !editable) throw new CommandFailure("not_permitted");
        if (wanted.provider === "refused") {
          throw new CommandFailure("invalid_request", "`command` holds what looks like a key");
        }
        const folder = providersFolder(editable);
        const added = more.filter((d) => !domains[name]?.includes(d));
        const whole = [...(domains[name] ?? []), ...added];
        if (write) {
          domains[name] = whole;
          const list = describedOn(name).filter((p) => p.provider !== wanted.provider);
          const isolated = container && { ...container, program_found: true, key_readable: container.key_file ? true : null };
          all.described[name] = [...list, { ...wanted, container: isolated }];
          const { provider, quota, note } = wanted;
          const row = { provider, environment: name, configured: true, responds: null, quota, note };
          configuration.providers = [...configuration.providers.filter((p) => p.provider !== provider || p.environment !== name), row];
        }
        return {
          written: write,
          file: `${folder}/providers.toml`,
          section: sectionOf({ ...wanted, container }),
          egress_file: `${folder}/egress.toml`,
          domains_added: added,
          egress: added.length ? `domains = ${JSON.stringify(whole)}\n` : null,
        };
      }),
    saveProviderKey: (name) =>
      answer(() => {
        if (reachable(name).address !== null) throw new CommandFailure("not_permitted");
      }),
    removeProvider: (name, provider) =>
      answer(() => {
        if (reachable(name).address !== null) throw new CommandFailure("not_permitted");
        all.described[name] = describedOn(name).filter((p) => p.provider !== provider);
        configuration.providers = configuration.providers.filter((p) => p.provider !== provider || p.environment !== name);
      }),
    groups: () => answer(() => all.groups),
    // An environment named `*refusing*` refuses every group.
    saveGroup: ({ name, description, context, create }) =>
      answer(() => {
        let group = all.groups.find((g) => g.name === name);
        if (create && (group || all.projects.some((p) => p.id === name))) throw new CommandFailure("name_taken");
        const remote = context && (context.split("/").length === 2 ? `github/${context}` : context);
        if (!group) all.groups.push((group = { name, values: [], places: [] }));
        const { values, places } = group;
        let value = values.find((v) => v.description === description && v.context === remote);
        if (!value) values.push((value = { description, context: remote, environments: [] }));
        const saved: GroupSaved[] = [];
        for (const { name: environment, status, info } of environments) {
          if (environment === null || (info?.roles && !info.roles.includes("dev"))) continue;
          let place = places.find((p) => p.environment === environment);
          if (!place) places.push((place = { environment, state: "missing", context: null }));
          const code = status !== "ok" ? "unreachable" : environment.includes("refusing") ? "repo_in_use" : null;
          const error = code && { code, message: `${code} on ${environment}` };
          let removed = null;
          if (!code) {
            for (const v of values) v.environments = v.environments.filter((e) => e !== environment);
            value.environments.push(environment);
            if ((place.context?.remote ?? null) !== remote) {
              removed = place.context?.key.fingerprint ?? null;
              const dir = `/home/agent/spillway/${name}/context`;
              const key = { fingerprint: null };
              place.context = remote ? { remote, dir, cloned: false, commit: null, last_fetch: null, key } : null;
            }
          }
          saved.push({ environment, error, removed_key: removed });
        }
        group.values = values.filter((v) => v.environments.length > 0);
        const said = new Set(group.values.flatMap((v) => v.environments));
        for (const place of places) {
          if (said.has(place.environment)) place.state = group.values.length === 1 ? "same" : "different";
        }
        return saved;
      }),
    syncGroup: (environment, name, remote) =>
      answer((): ContextKey | null => {
        reachable(environment);
        const group = all.groups.find((g) => g.name === name);
        if (group?.values.length !== 1 || group.values[0]!.context !== remote) throw new CommandFailure("values_differ");
        const context = group.places.find((p) => p.environment === environment)?.context;
        if (!context) throw new Error("invalid_request");
        const repository = context.remote.replace(/^github\//, "");
        const fingerprint = "SHA256:made-up-context-key";
        const known = `${environment}/${repository}`;
        if (!context.cloned && !contextKeys.has(known)) {
          contextKeys.add(known);
          return {
            page: `https://github.com/${repository}/settings/keys/new`,
            title: `spillway-agent@${environment}`,
            public_key: "ssh-ed25519 AAAAmade-up-context",
            fingerprint,
          };
        }
        Object.assign(context, {
          cloned: true,
          commit: "0123456789abcdef0123456789abcdef01234567",
          last_fetch: new Date().toISOString(),
          key: { fingerprint },
        });
        return null;
      }),
    markRead: (ids, mark = true) => answer(() => ids.forEach((id) => void (mark ? read.add(id) : read.delete(id)))),
    probeEnvironment: (name, address) => answer(() => offered(name, address)),
    addEnvironment: (name, address, fingerprint) =>
      answer(() => {
        const found = offered(name, address);
        if (found.fingerprint !== fingerprint) throw new CommandFailure("fingerprint_changed");
        // What the server already declares; one whose address says so is an orchestrator.
        const model = environments.find((e) => e.info?.kind === "remote")?.info;
        const roles: Role[] = address.includes("orchestrator") ? ["orchestrator"] : ["dev"];
        const info =
          model && !found.blocked
            ? { ...model, name, roles, runner: null, usage: { workspaces: 0 }, warnings: [] }
            : null;
        environments.push({
          name,
          address,
          status: found.blocked ? "incompatible" : "ok",
          reason: found.blocked,
          version: found.version,
          last_contact: null,
          info,
          stats: null,
          checks: null,
          repositories: info ? [] : null,
          workspaces: info ? [] : null,
        });
        return found;
      }),
    githubStatus: () => answer(() => account),
    githubApp: () => answer(() => ({ ...app })),
    checkGithubApp: (clientId) =>
      answer(() => {
        if (!/^[\w.-]{1,100}$/.test(clientId)) throw new CommandFailure("invalid_request");
        if (/^\d+$/.test(clientId)) throw new CommandFailure("unknown_client_id");
        app.client_id = clientId;
        return { ...app };
      }),
    openDocumentation: () => answer(() => undefined),
    githubAccess: () =>
      answer(() => {
        if (!account) throw new Error("not linked to GitHub");
        return all.access;
      }),
    startGithubLink: () =>
      answer(() => {
        if (app.client_id === null) throw new Error("no GitHub App is set (no_github_app)");
        if (all.keychain === "missing") {
          throw new CommandFailure(
            "keychain_missing",
            "the system keychain is missing: no program keeps secrets in this session (The name is not activatable)",
          );
        }
        if (all.keychain) {
          throw new CommandFailure(
            "keychain_unavailable",
            "the system keychain refused to keep the token: Cannot create an item in a locked collection",
          );
        }
        polls = 1;
        return { code: "ABCD-1234", page: "https://github.com/login/device", interval: 1 };
      }),
    pollGithubLink: () =>
      answer(() => {
        if (polls === null) throw new Error("no_link_pending");
        if (polls-- > 0) return null;
        polls = null;
        return (account = "octo-example");
      }),
    unlinkGithub: () =>
      answer(() => {
        account = null;
        polls = null;
      }),
    githubRepositories: (page) =>
      answer(() => {
        if (!account) throw new Error("not linked to GitHub");
        const repositories = [
          { repository: "acme/demo-api", private: true, spillway: true },
          { repository: "acme/demo-docs", private: false, spillway: false },
          { repository: "acme/demo-legacy", private: true, spillway: null },
        ];
        return { repositories: page === 1 ? repositories : [], more: false, installed: true };
      }),
    githubOwners: () =>
      answer(() => {
        if (!account) throw new Error("not linked to GitHub");
        return [
          { account, organization: false },
          { account: "acme", organization: true },
        ];
      }),
    openGithubPage: (page, repository) =>
      answer(() => {
        if (page === "deploy-key") added.add(`github/${repository}`);
        if (page === "apps" && !all.access.length) all.access.push(installed);
        // The operator adds the key there.
        if (page === "ssh-key") delete all.refused.git;
      }),
    trustGithub: () =>
      answer(() => {
        delete all.refused.git;
      }),
    workstationKey: () => answer(() => MADE_UP_KEY),
    createWorkstationKey: () =>
      answer(() => {
        hasKey = true;
        // Not yet at GitHub.
        all.refused.git = ["git_key_refused"];
        return MADE_UP_KEY;
      }),
    openWorkstationKey: (passphrase) =>
      answer(() => {
        if (passphrase === "wrong") throw new CommandFailure("key_passphrase");
        delete all.refused.git;
        locked = null;
      }),
    recoverWorkstationKey: (passphrase) =>
      answer(() => {
        if (passphrase === "wrong") throw new CommandFailure("key_passphrase");
        all.refused.git = ["git_key_refused"];
        return MADE_UP_KEY;
      }),
    checkProject: (check, environment, wanted) =>
      answer(() => {
        reachable(environment);
        // A name to see it with: this workstation has no key until one is created.
        if (check === "git" && "name" in wanted && wanted.name === "demo-no-key" && !hasKey)
          throw new CommandFailure("git_key_missing");
        // Another one: neither Git nor the local environment says who commits.
        if (check === "git" && "name" in wanted && wanted.name === "demo-no-identity")
          throw new CommandFailure("git_identity_missing");
        const why = all.refused[check];
        if (why) throw new CommandFailure(why[0], "", why[1] ?? null);
        const adopted = "repository" in wanted && wanted.repository === "acme/demo-api";
        return adopted && ["tools", "release", "git"].includes(check) ? "not_needed" : "good";
      }),
    installProjectTool: () =>
      answer(() => {
        delete all.refused.tools;
      }),
    deployments: () => answer(() => deployments),
    createProject: ({ environment, name, owner, brief = false }) =>
      answer(() => {
        const repository = `${owner || account}/${name}`;
        briefs.created(repository, brief);
        return begin(environment, repository);
      }),
    briefs: () => answer(briefs.list),
    startBrief: (...args) => answer(() => briefs.start(...args)),
    openBrief: (repository) => answer(() => briefs.open(repository)),
    saveBrief: (repository, content) => answer(() => briefs.save(repository, content)),
    dropBrief: (repository) => answer(() => briefs.drop(repository)),
    proposeBrief: (repository) =>
      answer(() => {
        pushTo(repository);
        return briefs.propose(repository);
      }),
    projectDefinition: (repository) => answer(() => briefs.status(repository)),
    deployProject: (environment, repository) => answer(() => begin(environment, repository)),
    stepDeployment: (environment, repository) => answer(() => step(environment, repository)),
    assignProject: (environment, repository) =>
      answer(() => {
        const project = repository.split("/")[1]!;
        const chosen = configuration.defaults?.orchestrator ?? "";
        const managing = all.orchestrators.find((o) => o.projects.includes(project));
        if (managing) return { orchestrator: managing.environment, already: true };
        const target = chosen || "local";
        const found = all.orchestrators.find((o) => o.environment === target);
        if (!found) {
          if (!chosen) return { orchestrator: null, already: false };
          throw new CommandFailure("orchestrator_missing", "", target);
        }
        if (environment === "local" && target !== "local") throw new CommandFailure("orchestrator_elsewhere", "", target);
        if (found.state === "stopped") throw new CommandFailure("orchestrator_stopped", "", target);
        orchestrator(target);
        found.projects = [...found.projects, project].sort();
        return { orchestrator: target, already: false };
      }),
    abandonDeployment: (environment, repository) =>
      answer(() => {
        const found = find(environment, repository);
        if (!found) throw new Error("invalid_request");
        deployments.splice(deployments.indexOf(found), 1);
      }),
    orchestrators: () => answer(() => all.orchestrators),
    startOrchestrator: () =>
      answer(() => {
        reachable("local");
        const found = all.orchestrators.find((o) => o.environment === "local");
        if (found?.state === "running") return;
        const started = { environment: "local", version: "0.1.0", projects: [], stopped: [], ...found };
        Object.assign(started, { state: "running", since: new Date().toISOString(), own: true });
        all.orchestrators = [started as Orchestrator, ...all.orchestrators.filter((o) => o !== found)];
      }),
    stopOrchestrator: () =>
      answer(() => {
        const found = all.orchestrators.find((o) => o.environment === "local");
        if (found?.state === "running" && !found.own) throw new CommandFailure("orchestrator_not_ours");
        if (found) Object.assign(found, { state: "stopped", since: null, own: false });
      }),
    tasks: () => answer(() => collected(all.tasks, (t) => t.orchestrator)),
    // Nothing moves by itself here.
    localNow: () => answer(() => null),
    // The events were read before an environment fell silent: all are kept.
    activity: () => answer(() => ({ items: all.activity, missing: [] })),
    // What the workstation recorded does not depend on who answers now.
    journal: () =>
      answer(() => ({ ...collected(all.journal, (l) => ("event" in l ? "" : l.environment)), unreadable: [] })),
    notices: () =>
      answer(() => ({ items: all.notices.map((n) => ({ ...n, read: read.has(n.id) })), missing: [] })),
    configuration: () => answer(() => configuration),
    desktop: () => answer(() => ({ tray: true, paused: false })),
    testNotification: () => answer(() => undefined),
    quit: () => answer(() => undefined),
    quitShown: () => answer(() => undefined),
    saveConfiguration: (change) => answer(() => (configuration = { ...configuration, ...change })),
    listEnvironments: () => answer(() => environments),
    attention: () =>
      answer(() =>
        // The most severe first, as the core.
        [...rulesToFix(), ...all.attention.filter(holds)].sort((a, b) => +(b.severity === "danger") - +(a.severity === "danger")).map((i) => ({
          ...i,
          ...(i.type === "cpu" || i.type === "memory"
            ? { threshold: thresholdOf(i.environment, i.type) }
            : {}),
          read: read.has(i.id),
        })),
      ),
    projects: () => answer(() => all.projects),
    history: (name, from, to, step) =>
      answer(() => {
        const environment = reachable(name);
        return environment.stats
          ? curve(environment, from, to, step)
          : { from, to, step, points: [] };
      }),
    listRuns: (name) => answer(() => reading(name, runs)),
    listWorktrees: (name) => answer(() => reading(name, worktrees)),
    listRoutes: (name) => answer(() => (reachable(name), routes[name] ?? [])),
    containers: (name, slug) => answer(() => (reachable(name), containers[slug] ?? [])),
    logs: (name, slug) => answer(() => (reachable(name), logs[slug] ?? [])),
  };
}
