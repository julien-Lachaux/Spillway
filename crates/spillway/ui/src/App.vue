<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, provide, ref, shallowRef, useTemplateRef, watch } from "vue";

import { performKey, watchKey, WATCH_MS } from "./actions";
import { helpKey } from "./documentation/help";
import HelpPanel from "./documentation/HelpPanel.vue";
import { language, pageOf, pagesOf, translate, type Place as Topic } from "./documentation/pages";
import { helpFor, topicOf } from "./documentation/topics";
import BaseButton from "./components/BaseButton.vue";
import CommandPalette, { type Entry } from "./components/CommandPalette.vue";
import EmptyState from "./components/EmptyState.vue";
import EnvironmentBanner from "./components/EnvironmentBanner.vue";
import SectionIcon from "./components/SectionIcon.vue";
import FormDialog from "./components/FormDialog.vue";
import StatusBar from "./components/StatusBar.vue";
import ToastItem from "./components/ToastItem.vue";
import TopBar from "./components/TopBar.vue";

import type { DataClient } from "./data/client";
import type {
  Collected,
  Configuration,
  EnvironmentSnapshot,
  Issue,
  KnownGroup,
  Notice,
  Orchestrator,
  ProjectGroup,
  ProjectRules,
  Settings,
  TrackedTask,
} from "./data/types";
import {
  href,
  places,
  replace,
  screens,
  sections,
  useHistory,
  useRoute,
  type Place,
  type Screen,
} from "./route";
import ActivityScreen from "./screens/ActivityScreen.vue";
import AddEnvironmentScreen from "./screens/AddEnvironmentScreen.vue";
import BriefScreen from "./screens/BriefScreen.vue";
import LinkGithubScreen from "./screens/LinkGithubScreen.vue";
import NewProjectScreen from "./screens/NewProjectScreen.vue";
import ConfigurationScreen from "./screens/ConfigurationScreen.vue";
import JournalScreen from "./screens/JournalScreen.vue";
import OrchestratorScreen from "./screens/OrchestratorScreen.vue";
import TaskScreen from "./screens/TaskScreen.vue";
import TasksScreen from "./screens/TasksScreen.vue";
import { useShortcuts } from "./shortcuts";
import { displayKey, useDisplay } from "./display";
import EditGroupScreen from "./screens/EditGroupScreen.vue";
import GroupScreen from "./screens/GroupScreen.vue";
import GroupsScreen from "./screens/GroupsScreen.vue";
import NewTaskScreen from "./screens/NewTaskScreen.vue";
import NewWorkspaceScreen from "./screens/NewWorkspaceScreen.vue";
import NotificationsScreen from "./screens/NotificationsScreen.vue";
import WelcomeScreen from "./screens/WelcomeScreen.vue";
import { keysOf, type Action } from "./keys";
import DocumentationScreen from "./screens/DocumentationScreen.vue";
import DeploymentScreen from "./screens/DeploymentScreen.vue";
import EnvironmentScreen from "./screens/EnvironmentScreen.vue";
import EnvironmentsScreen from "./screens/EnvironmentsScreen.vue";
import { environmentName, linked, ownThresholdsKey, projectNamed, thresholds, thresholdsKey, welcomeSteps } from "./model";
import QuitDialog from "./components/QuitDialog.vue";
import OverviewScreen from "./screens/OverviewScreen.vue";
import ProjectScreen from "./screens/ProjectScreen.vue";
import ProjectsScreen from "./screens/ProjectsScreen.vue";
import RulesScreen from "./screens/RulesScreen.vue";
import RunnersScreen from "./screens/RunnersScreen.vue";
import WorkspaceScreen from "./screens/WorkspaceScreen.vue";
import WorkspacesScreen from "./screens/WorkspacesScreen.vue";
import { sshAgentKey, waitingKey, waitingOf } from "./approvals";
import ApprovalsScreen from "./screens/ApprovalsScreen.vue";
import { approvalText, briefText, deployText, emptyText, groupText, projectFormText, text, wizardText } from "./strings";
import { explain } from "./failure";
import { githubKey } from "./github";
import { keep, reread, useLoad } from "./load";
import { newer, renewed } from "./local";
import { newsOf } from "./news";
import { useRefresh } from "./refresh";
import SidebarBar from "./components/SidebarBar.vue";
import WindowControls from "./components/WindowControls.vue";
import ZoomNote from "./components/ZoomNote.vue";
import { fakeWindow, type AppWindow } from "./data/window";
import SplitHandle from "./components/SplitHandle.vue";
import { ICONS, MAX, useSidebar } from "./sidebar";
import { useToasts } from "./toasts";

const props = withDefaults(defineProps<{ client: DataClient; frame?: AppWindow }>(), { frame: () => fakeWindow() });
const display = useDisplay(props.frame);
provide(displayKey, display);
const { zoom, said: zoomSaid } = display;

const placeTitles = {
  welcome: text.welcome,
  "add-environment": text.addEnvironment,
  "link-github": text.linkGithub,
  "new-project": text.newProject,
  "new-group": groupText.create,
  approvals: approvalText.screen,
  deployment: text.sections.projects,
  brief: text.sections.projects,
};

const environments = shallowRef<EnvironmentSnapshot[] | null>(null);
const issues = shallowRef<Issue[]>([]);
/** `null`: they could not be read. */
const notices = shallowRef<Collected<Notice> | null>(null);
const news = computed(() => newsOf(issues.value, notices.value?.items ?? []));
const projects = shallowRef<ProjectGroup[]>([]);
const groups = shallowRef<KnownGroup[]>([]);
const tasks = shallowRef<Collected<TrackedTask>>({ items: [], missing: [] });
const configuration = shallowRef<Configuration | null>(null);
const orchestrators = shallowRef<Orchestrator[] | null>(null);
const rules = shallowRef<Collected<ProjectRules> | null>(null);
const failed = ref(false);
const palette = ref(false);
const sidebar = useSidebar();
const { width: sidebarWidth, hidden: sidebarHidden, peeking, folded, dragging } = sidebar;
const sidebarBar = useTemplateRef("sidebarBar");
/** Hides the sidebar, or keeps it shown. The focus follows: it never stays on what is gone. */
async function toggleSidebar(): Promise<void> {
  const inside = document.activeElement?.closest("#sidebar, #show-sidebar");
  sidebar.toggle();
  await nextTick();
  if (!inside) return;
  if (sidebarHidden.value) document.getElementById("show-sidebar")?.focus();
  else sidebarBar.value?.focus();
}
const route = useRoute();
const { depth, furthest } = useHistory();
// Come from the edge, it leaves by itself or with Escape: the focus it held goes to what shows it.
watch(peeking, async (now) => {
  if (now || !sidebarHidden.value || !document.activeElement?.closest("#sidebar")) return;
  await nextTick();
  document.getElementById("show-sidebar")?.focus();
});
/** What was opened from the sidebar keeps it there: the focus goes back to it on closing. */
let pointerGone = false;
function enterSidebar(): void {
  pointerGone = false;
  sidebar.enter();
}
function leaveSidebar(): void {
  pointerGone = true;
  if (!palette.value) sidebar.leave();
}
// No other leave comes once the palette is closed: without this the menu would stay.
watch(
  () => Boolean(palette.value),
  (open) => {
    if (!open && pointerGone) sidebar.leave();
  },
);
const goBack = () => depth.value > 0 && history.back();
const goForward = () => depth.value < furthest.value && history.forward();
const environment = computed(() =>
  route.value.screen === "environments" && route.value.item !== null
    ? (environments.value?.find(
        (e): e is EnvironmentSnapshot & { name: string } => e.name === route.value.item,
      ) ?? null)
    : null,
);
const linkedProjects = computed(() =>
  projects.value.map((p) => linked(p, environments.value ?? [])),
);
const project = computed(() =>
  route.value.screen === "projects" && route.value.item !== null
    ? projectNamed(linkedProjects.value, route.value.item)
    : null,
);
const task = computed(() =>
  route.value.screen === "tasks" && route.value.item !== null
    ? (tasks.value.items.find((t) => `${t.orchestrator}/${t.task.id}` === route.value.item) ?? null)
    : null,
);
/** The item of a workspace is `<environment>/<slug>`: a slug is unique per environment only. */
const workspace = computed(() => {
  const { screen, item } = route.value;
  if (screen !== "workspaces" || item === null) return null;
  for (const e of environments.value ?? []) {
    const found = e.workspaces?.find((w) => `${e.name}/${w.slug}` === item);
    if (found && e.name !== null) {
      return { environment: e as EnvironmentSnapshot & { name: string }, workspace: found };
    }
  }
  return null;
});
/** The item of a deployment is `<environment>/<owner>/<repo>`. */
const deployment = computed(() => {
  const { screen, item } = route.value;
  const [at, owner, repo, ...rest] = (screen === "deployment" && item?.split("/")) || [];
  return at && owner && repo && !rest.length ? { environment: at, repository: `${owner}/${repo}` } : null;
});
/** The item of a brief is `<owner>/<repo>`. */
const brief = computed(() => {
  const { screen, item } = route.value;
  return screen === "brief" && item && /^[^/]+\/[^/]+$/.test(item) ? item : null;
});
const group = computed(() => (route.value.screen === "groups" ? route.value.item : null));
const title = computed(
  () =>
    environment.value?.name ??
    project.value?.id ??
    workspace.value?.workspace.branch ??
    task.value?.task.title ??
    groups.value.find((g) => g.name === group.value)?.name ??
    (deployment.value && deployText.title(deployment.value.repository, deployment.value.environment)) ??
    (brief.value && briefText.title(brief.value)) ??
    (newTask.value
      ? text.newTask
      : newWorkspace.value
        ? text.newWorkspace
        : creating.value
          ? creating.value.title
          : route.value.screen === "welcome"
          ? wizardText.title
          : (placeTitles[route.value.screen as keyof typeof placeTitles] ??
            text.sections[route.value.screen as Screen])),
);
/** The creation form shown, over the list it adds to. */
const creating = computed((): { list: "workspaces" | "tasks" | "environments" | "groups" | "projects"; title: string; item?: string } | null => {
  if (newWorkspace.value) return { list: "workspaces", title: text.newWorkspace };
  if (newTask.value) return { list: "tasks", title: text.newTask };
  if (route.value.screen === "add-environment") {
    return { list: "environments", title: text.addEnvironment };
  }
  if (route.value.screen === "new-group") return { list: "groups", title: groupText.create };
  const edited = route.value.part === "edit" && groups.value.find((g) => g.name === group.value);
  if (edited) return { list: "groups", title: groupText.editName(edited.name), item: edited.name };
  if (route.value.screen === "new-project") {
    const title = route.value.item === null ? projectFormText.createTitle : projectFormText.linkTitle;
    return { list: "projects", title };
  }
  return null;
});
/** The title of the page: under a form, the one of its list. */
const pageTitle = computed(() =>
  creating.value ? (creating.value.item ?? text.sections[creating.value.list]) : title.value,
);
/** Leaves a form for where it was opened from. */
function leave(): void {
  if (depth.value > 0) history.back();
  else if (creating.value) replace(href(creating.value.list, creating.value.item));
  else replace(href("projects"));
}
/** Where the screens outside the sections belong. */
const placeParents: Record<Exclude<Place, Screen>, Screen> = {
  welcome: "overview",
  "add-environment": "environments",
  "link-github": "configuration",
  "new-project": "projects",
  "new-group": "groups",
  approvals: "projects",
  deployment: "projects",
  brief: "projects",
};
/** The page of the documentation shown; the first one for an unknown name. */
const topic = computed<Topic>(() => {
  const { item, part } = route.value;
  if (item === null || !pageOf("en", item)) return { page: "guide/start", part: null };
  try {
    return { page: item, part: part && decodeURIComponent(part) };
  } catch {
    return { page: item, part: null };
  }
});
/** The place of the shortcuts, inside the configuration. */
const SHORTCUTS = "shortcuts";
const parent = computed(() => {
  if (creating.value && !creating.value.item) return null;
  const { screen, item } = route.value;
  const section = screen in placeParents
    ? placeParents[screen as keyof typeof placeParents]
    : item === null || screen === "configuration" || screen === "orchestrator" || screen === "rules" || screen === "docs"
      ? null
      : screen === "tasks"
        ? "orchestrator"
        : (screen as Screen);
  return section && { label: text.sections[section], href: href(section) };
});
const newTask = computed(() => route.value.screen === "tasks" && route.value.item === "new");
/** A slug is shown as `<environment>/<slug>`: `new` alone names none. */
const newWorkspace = computed(
  () => route.value.screen === "workspaces" && route.value.item === "new",
);
const unread = computed(() => news.value.filter((i) => !i.read).length);
const keys = computed(() => keysOf(configuration.value?.shortcuts ?? {}));
/** The section of the sidebar the screen belongs to. */
const current = computed(() =>
  route.value.screen === "tasks"
    ? "orchestrator"
    : route.value.screen === "add-environment"
      ? "environments"
      : route.value.screen === "new-group"
        ? "groups"
        : ["new-project", "deployment", "brief", "approvals"].includes(route.value.screen)
          ? "projects"
          : route.value.screen,
);
/** The keys of a section, shown beside it while the shortcuts are on. */
const hint = (action: Action) => {
  const key = keys.value[action];
  if (!configuration.value?.shortcuts_enabled || !key) return undefined;
  return action.startsWith("go:") ? `g ${key}` : key;
};
/** What the palette reaches, under its categories: an entry does not repeat the name of its own. */
const entries = computed<Entry[]>(() => {
  const all = environments.value ?? [];
  const under = (category: keyof typeof text.categories, list: Omit<Entry, "category">[]) =>
    list.map((entry) => ({ ...entry, category: text.categories[category] }));
  const place = (p: (typeof places)[number]) => ({ label: placeTitles[p], href: href(p) });
  // Both are read or gone through again; the other places add something.
  const shown = (p: (typeof places)[number]) => p === "welcome" || p === "approvals";
  return [
    ...under("actions", [
      { label: text.newWorkspace, href: href("workspaces", "new"), keys: hint("workspace-new") },
      { label: text.newTask, href: href("tasks", "new"), keys: hint("task-new") },
      ...places.filter((p) => !shown(p)).map(place),
    ]),
    ...under("navigation", [
      ...screens.map((s) => ({
        label: text.sections[s],
        href: href(s),
        keys: (sections as string[]).includes(s) ? hint(`go:${s}` as Action) : undefined,
      })),
      ...places.filter(shown).map(place),
      { label: text.shortcutsTitle, href: href("configuration", SHORTCUTS) },
    ]),
    ...under("environments", all.flatMap((e) => (e.name === null ? [] : [{ label: e.name, href: href("environments", e.name) }]))),
    ...under("projects", projects.value.map((p) => ({ label: p.id, href: href("projects", p.id) }))),
    ...under("workspaces", all.flatMap((e) =>
      (e.workspaces ?? []).map((w) => ({
        label: `${w.slug} (${environmentName(e)})`,
        href: href("workspaces", `${e.name}/${w.slug}`),
      })),
    )),
    ...under("tasks", tasks.value.items.map((t) => ({ label: t.task.title, href: href("tasks", `${t.orchestrator}/${t.task.id}`) }))),
    ...under("documentation", pagesOf(language.value).map((p) => ({ label: p.title, href: href("docs", p.name) }))),
  ];
});
/** The environments the screen is about that do not answer, or speak another contract. */
const troubled = computed(() => {
  const all = environments.value ?? [];
  const { screen, item } = route.value;
  const name =
    environment.value?.name ??
    workspace.value?.environment.name ??
    task.value?.orchestrator ??
    null;
  const shown = screen === "environments" && item === null ? all : all.filter((e) => e.name === name);
  return shown.filter((e) => e.status === "stale" || e.status === "incompatible");
});
const content = useTemplateRef("content");
const heading = useTemplateRef("heading");

/** When what is shown was read. */
const readAt = shallowRef<string | null>(null);
const refreshing = ref(false);
/** The last reading in the background failed: what is shown is the one before. */
const missed = ref(false);
/** Said to a screen reader about the reading. */
const refreshSaid = ref("");
/** The last reading started: an older one that ends after it is dropped. */
let readings = 0;
/** Actions running: each reads the data again when it ends. */
let acting = 0;

/** Until the first screen is shown: only then may the first launch open. */
let starting = true;

/** What changes without the operator. The settings are read apart. */
function live() {
  return Promise.all([
    props.client.listEnvironments(),
    props.client.attention(),
    props.client.projects(),
    props.client.tasks(),
    props.client.groups(),
    props.client.orchestrators().catch(() => null),
    props.client.rules().catch(() => null),
    props.client.notices().catch(() => null),
  ]);
}
function put([all, waiting, grouped, tracked, known, processes, reactions, ended]: Awaited<ReturnType<typeof live>>): void {
  rules.value = reactions;
  notices.value = ended;
  orchestrators.value = processes;
  tasks.value = tracked;
  issues.value = waiting;
  projects.value = grouped;
  groups.value = known;
  environments.value = all;
  readAt.value = new Date().toISOString();
  missed.value = false;
}

async function load(): Promise<void> {
  const mine = ++readings;
  failed.value = false;
  try {
    const [found, settings] = await Promise.all([live(), props.client.configuration()]);
    if (mine !== readings) return;
    configuration.value = renewed(configuration.value, settings);
    await reread(() => put(found));
    const [all, , grouped] = found;
    // A workstation where nothing is set up yet, or whose first launch was left before its end,
    // opened on its first screen.
    const { closed, step } = settings.welcome;
    const unfinished = !closed && grouped.length === 0 && (all.length <= 1 || step !== undefined);
    if (starting && unfinished && ["", "#/overview"].includes(location.hash)) {
      replace(step ? href("welcome", String(welcomeSteps.indexOf(step) + 1)) : href("welcome"));
    }
    starting = false;
  } catch {
    if (mine === readings) failed.value = true;
  }
}

/** Read again behind what is shown, which stays until the answer. `asked`: by the operator. */
async function refresh(asked = false): Promise<void> {
  if (refreshing.value || acting > 0) return;
  // Nothing is shown yet: the first reading is to be done, not a newer one.
  if (environments.value === null || failed.value) return load();
  const mine = ++readings;
  refreshing.value = true;
  if (asked) refreshSaid.value = text.refreshing;
  try {
    // The providers are asked to every orchestrator: only for who looks at them, or asks.
    const wanted = asked || route.value.screen === "configuration";
    const [found, settings] = await Promise.all([
      live(),
      wanted ? props.client.configuration().catch(() => null) : null,
    ]);
    if (mine !== readings) return;
    askedOfGithub = asked;
    await holdingFocus(() =>
      reread(() => {
        if (settings) configuration.value = renewed(configuration.value, settings);
        put(found);
      }, asked),
    );
    askedOfGithub = false;
    refreshSaid.value = asked ? text.refreshed : "";
  } catch {
    if (mine !== readings) return;
    missed.value = true;
    refreshSaid.value = text.refreshMissed;
  } finally {
    refreshing.value = false;
  }
}

/** What had the focus may be gone with what is no longer there. */
async function holdingFocus(change: () => Promise<void>): Promise<void> {
  const focused = document.activeElement;
  await change();
  if (focused && !focused.isConnected) heading.value?.focus();
}

/** The last answer of the workstation that had everything read again. */
let followed = "";
/** Between two readings, what the workstation says of itself. Nothing is said to a screen reader. */
async function follow(): Promise<void> {
  const quiet = () => !refreshing.value && acting === 0 && !failed.value;
  if (environments.value === null || !quiet()) return;
  const mine = readings;
  // The next reading of everything says what is wrong.
  const now = await props.client.localNow().catch(() => null);
  if (!now || mine !== readings || !quiet()) return;
  const found = newer(now, {
    environments: environments.value,
    tasks: tasks.value,
    orchestrators: orchestrators.value,
  });
  if (found.tasks || found.orchestrators) {
    await holdingFocus(() =>
      keep(() => {
        if (found.tasks) tasks.value = found.tasks;
        if (found.orchestrators) orchestrators.value = found.orchestrators;
      }),
    );
  }
  // Once for the same answer: a list that kept disagreeing would open connections without end.
  const said = JSON.stringify(now);
  if (found.moved && said !== followed) {
    followed = said;
    await refresh();
  }
}

/** A screen read something that may need attention. */
async function readIssues(): Promise<void> {
  // The page has its answer already: the next load tries again.
  issues.value = await props.client.attention().catch(() => issues.value);
}

async function save(change: Partial<Settings>): Promise<void> {
  configuration.value = await props.client.saveConfiguration(change);
  // The thresholds change what needs attention.
  if (change.thresholds || change.environment_thresholds) issues.value = await props.client.attention();
}
async function testProviders(provider?: string): Promise<Configuration> {
  const before = configuration.value;
  const next = await props.client.testProviders(provider);
  if (provider === undefined || !before) {
    configuration.value = next;
    return next;
  }
  // One provider tested: the other rows stay as they were. A row of this provider that got no
  // answer is kept, without the result of an earlier test.
  configuration.value = {
    ...next,
    providers: before.providers.map((one) =>
      one.provider !== provider
        ? one
        : (next.providers.find((p) => p.provider === provider && p.environment === one.environment) ?? { ...one, responds: null }),
    ),
  };
  return next;
}

const { toasts, show, close } = useToasts();
provide(
  thresholdsKey,
  computed(() => configuration.value?.thresholds ?? thresholds),
);
provide(
  ownThresholdsKey,
  computed(() => configuration.value?.environment_thresholds ?? {}),
);
provide(
  sshAgentKey,
  computed(() => configuration.value?.ssh_agent ?? false),
);
provide(
  waitingKey,
  computed(() => waitingOf(environments.value ?? [])),
);
/** The operator wants what GitHub says now. */
let askedOfGithub = false;
const onGithub = useLoad(() => props.client.workspacesOnGithub(askedOfGithub));
provide(
  githubKey,
  computed(() => ({ environments: environments.value ?? [], workspaces: onGithub.value ?? null })),
);
provide(performKey, async (action, done) => {
  const from = location.hash;
  acting++;
  // A failed action may have changed something: read again in both cases.
  try {
    await action();
  } catch (error) {
    // The screen that asked shows why; once left, nothing else would.
    if (location.hash !== from) {
      show("error", explain(error).text);
    }
    throw error;
  } finally {
    acting--;
    await load();
  }
  const said = typeof done === "string" ? done : done();
  if (said) show("ok", said);
  await nextTick();
  // What had the focus may be gone with what the action removed.
  if (!document.activeElement || document.activeElement === document.body) heading.value?.focus();
});

/** Starts asked from here and not answered yet. */
const asked = ref(0);
provide(watchKey, async (action) => {
  asked.value++;
  try {
    return await action();
  } finally {
    asked.value--;
  }
});
/** A start moves on by itself: read the environments again while one is shown or awaited. */
const watching = computed(() => asked.value > 0 || workspace.value?.workspace.state === "starting");
watch(watching, (on, _, onCleanup) => {
  if (!on) return;
  let timer: ReturnType<typeof setTimeout>;
  let over = false;
  const next = () => {
    timer = setTimeout(async () => {
      try {
        const all = await props.client.listEnvironments();
        if (!over) environments.value = all;
      } catch {
        // What is shown stays; the next reading may answer.
      }
      if (!over) next();
    }, WATCH_MS);
  };
  next();
  onCleanup(() => {
    over = true;
    clearTimeout(timer);
  });
});

function dismiss(id: number, byHand: boolean): void {
  close(id);
  // The button that closed it is gone.
  if (byHand) heading.value?.focus();
}

/** Set while a tab changes the address: the focus stays on the tab. */
let turning = false;
function turn(tab: string): void {
  const before = route.value;
  replace(tab === "tasks" ? href("orchestrator") : href("orchestrator", tab));
  turning = route.value !== before;
}

/** A new screen is announced by moving the focus to its title, or to the part asked for. */
function arrive(): void {
  // A form's dialog takes the focus itself.
  if (creating.value) return;
  const { screen, item, part } = route.value;
  if (screen === "docs" && item !== null) {
    focusTopic("doc", topic.value);
    return;
  }
  const rubric =
    screen === "configuration" && item !== null
      ? document.getElementById(`configuration-${item}`)
      : screen === "projects" && part !== null
        ? document.getElementById(part)
        : null;
  (rubric ?? heading.value)?.focus();
}
function help(): void {
  const wanted = href("configuration", SHORTCUTS);
  if (location.hash === wanted) arrive();
  else location.hash = wanted;
}

/** The title of a page of the documentation, or one of its headings. */
function focusTopic(prefix: string, to: Topic): void {
  const { part } = translate(to, language.value);
  const found = part === null ? null : document.getElementById(`${prefix}-${part}`);
  (found ?? document.getElementById(prefix))?.focus();
}
function goToTopic(to: Topic): void {
  const wanted =
    to.part === null ? href("docs", to.page) : href("docs", to.page, encodeURIComponent(to.part));
  if (location.hash === wanted) arrive();
  else location.hash = wanted;
}

/** What the help panel shows; `null`: it is closed. */
const helped = shallowRef<Topic | null>(null);
/** What had the focus when it opened. */
let opener: Element | null = null;
async function openHelp(to: Topic): Promise<void> {
  if (helped.value === null) opener = document.activeElement;
  helped.value = to;
  await nextTick();
  focusTopic("help", to);
}
async function closeHelp(): Promise<void> {
  helped.value = null;
  await nextTick();
  const back = opener?.isConnected && opener !== document.body ? opener : document.getElementById("help-button");
  if (back instanceof HTMLElement) back.focus();
}
function toggleHelp(): void {
  if (route.value.screen === "docs") return;
  if (helped.value) void closeHelp();
  else void openHelp(helpFor(route.value));
}
function helpInSection(): void {
  const to = helped.value;
  helped.value = null;
  if (to) goToTopic(to);
}
provide(helpKey, (to) => void openHelp(to));
/** Escape closes the panel, unless something above it takes the key. */
function onEscape(event: KeyboardEvent): void {
  if (event.key !== "Escape" || event.defaultPrevented) return;
  const above = "[role=dialog], [role=alertdialog], [role=listbox], [role=menu], .row-menu[open], .key-form";
  if (document.querySelector(above) || sidebar.escape()) return;
  if (helped.value !== null) void closeHelp();
}
// While capturing: what closes on this key is still there.
onMounted(() => window.addEventListener("keydown", onEscape, true));
onUnmounted(() => window.removeEventListener("keydown", onEscape, true));
// The panel follows the screen, without taking the focus.
watch(route, (now, before) => {
  if (helped.value === null) return;
  if (now.screen === "docs") helped.value = null;
  else if (topicOf(now) !== topicOf(before)) helped.value = helpFor(now);
});

/** The tasks whose agent works here while the operator quits; `null`: nothing to ask. */
const quitting = shallowRef<string[] | null>(null);
const listening = props.frame.listen("quitting", async ({ payload }) => {
  quitting.value = payload;
  await nextTick();
  void props.client.quitShown();
});
onUnmounted(async () => (await listening)());
function stay(): void {
  quitting.value = null;
  // The orchestrator may have been stopped, or the agents ended.
  void refresh();
}

onMounted(load);
useRefresh(refresh, follow);
useShortcuts({
  enabled: () => configuration.value?.shortcuts_enabled === true,
  keys: () => keys.value,
  palette: () => (palette.value = environments.value !== null),
  help,
  contextHelp: toggleHelp,
  // The first launch has no sidebar: nothing would show what was changed.
  sidebar: () => {
    if (route.value.screen !== "welcome") void toggleSidebar();
  },
  back: goBack,
  forward: goForward,
  refresh: () => void refresh(true),
});
const windowTitle = computed(() =>
  route.value.screen === "docs"
    ? `${pageOf(language.value, topic.value.page)?.title} · ${title.value}`
    : title.value,
);
watch(() => creating.value?.title ?? windowTitle.value, (value) => (document.title = `${value} · Spillway`), { immediate: true });
watch(route, async () => {
  if (turning) {
    turning = false;
    return;
  }
  await nextTick();
  // A new screen starts at its top.
  if (content.value) content.value.scrollTop = 0;
  arrive();
});
</script>

<template>
  <QuitDialog v-if="quitting" :client="client" :tasks="quitting" @close="stay" />
  <!-- The first launch covers the window: neither sidebar nor status bar. -->
  <WelcomeScreen
    v-if="route.screen === 'welcome' && configuration && environments"
    :client="client"
    :environments="environments"
    :projects="projects.length"
    :welcome="configuration.welcome"
    :save="save"
    :step="route.item"
    :help="helped !== null"
    @help="toggleHelp"
  />
  <!-- The first launch has no bar of the application: this one moves and closes the window. It is
       drawn above, and reached after the steps, which take the focus. -->
  <header v-if="route.screen === 'welcome' && configuration && environments" class="topbar window-bar" data-tauri-drag-region="deep">
    <WindowControls :frame="frame" />
  </header>
  <!-- Under a dialog or the guided steps, the bar is out of reach: this takes its place to drag the
       window. A press on it is not one "outside" of what is open, and takes no focus from it. -->
  <div class="window-grip" aria-hidden="true" data-tauri-drag-region @pointerdown.stop @mousedown.prevent></div>
  <template v-if="!(route.screen === 'welcome' && configuration && environments)">
  <a class="skip" href="#content" @click.prevent="content?.focus()">{{ text.skip }}</a>
  <div class="shell">
    <!-- The left edge of the window, where the pointer rests to bring a hidden sidebar. -->
    <div v-if="sidebarHidden" class="edge" @pointerenter="sidebar.enterEdge" @pointerleave="sidebar.leaveEdge"></div>
    <nav
      id="sidebar"
      class="sidebar"
      :class="{ folded, tight: sidebarWidth < 216, peeking: sidebarHidden, away: sidebarHidden && !peeking, dragging }"
      :style="{ '--sidebar-now': `${sidebarWidth}px` }"
      :aria-label="text.sectionsLabel"
      @pointerenter="enterSidebar"
      @pointerleave="leaveSidebar"
    >
      <SidebarBar
        ref="sidebarBar"
        :hidden="sidebarHidden"
        @toggle="toggleSidebar"
        :back="depth > 0"
        :forward="depth < furthest"
        :refreshing="refreshing"
        @back="goBack"
        @forward="goForward"
        @refresh="refresh(true)"
      />
      <BaseButton class="search" :title="text.search" aria-keyshortcuts="Control+K" @click="palette = environments !== null">
        <SectionIcon screen="search" />
        <span class="label">{{ text.search }}</span> <kbd aria-hidden="true">{{ text.searchKeys }}</kbd>
      </BaseButton>
      <ul>
        <li v-for="screen in sections" :key="screen" :class="{ separated: screen === 'notifications' }">
          <!-- The title names the icon once the sidebar is too narrow for its words. -->
          <a :href="href(screen)" :title="text.sections[screen]" :aria-current="current === screen ? 'page' : undefined">
            <span class="nav-icon" :class="{ lit: screen === 'notifications' && unread }">
              <SectionIcon :screen="screen" />
              <span v-if="screen === 'notifications' && unread" class="bell-count" aria-hidden="true">{{ unread }}</span>
            </span>
            <span class="label">{{ text.sections[screen] }}</span>
            <span v-if="screen === 'notifications' && unread" class="visually-hidden">{{ text.unreadBadge(unread) }}</span>
            <kbd v-if="hint(`go:${screen}`)" aria-hidden="true">{{ hint(`go:${screen}`) }}</kbd>
          </a>
        </li>
      </ul>
      <SplitHandle
        controls="sidebar"
        :label="text.sidebarWidth"
        :value="sidebarWidth"
        :min="ICONS"
        :max="MAX"
        :value-text="folded ? text.sidebarIcons : text.sidebarPixels(sidebarWidth)"
        @drag="sidebar.drag"
        @key="sidebar.resizeKey"
        @reset="sidebar.reset"
      />
    </nav>
    <div class="column">
    <TopBar
      :client="client"
      :frame="frame"
      :news="news"
      :parent="parent"
      :read-at="readAt"
      :refreshing="refreshing"
      :missed="missed"
      :said="refreshSaid"
      :hidden="sidebarHidden"
      @show="toggleSidebar"
      :help="route.screen === 'docs' || route.screen === 'welcome' ? null : helped !== null"
      @help="toggleHelp"
    />
    <main id="content" ref="content" tabindex="-1">
      <div class="page-head">
        <div class="page-title">
          <div class="title-line">
            <h1 ref="heading" tabindex="-1">{{ pageTitle }}</h1>
            <span id="page-state"></span>
          </div>
          <div id="page-subtitle"></div>
        </div>
        <div id="page-actions"></div>
      </div>
      <EnvironmentBanner v-for="one in troubled" :key="environmentName(one)" :environment="one" />
      <div class="toasts">
        <div role="status" aria-atomic="false">
          <ToastItem v-for="toast in toasts.filter((t) => t.kind !== 'error')" :key="toast.id" :toast="toast" @close="(byHand) => dismiss(toast.id, byHand)" />
        </div>
        <ToastItem v-for="toast in toasts.filter((t) => t.kind === 'error')" :key="toast.id" :toast="toast" @close="(byHand) => dismiss(toast.id, byHand)" />
      </div>
      <!-- Before what waits for the environments: it is read without them. -->
      <DocumentationScreen
        v-if="route.screen === 'docs'"
        :client="client"
        :place="topic"
        :version="configuration?.version ?? null"
        @go="goToTopic"
      />
      <div v-else-if="failed" role="alert">
        <p>{{ text.loadFailed }}</p>
        <BaseButton @click="load()">{{ text.retry }}</BaseButton>
      </div>
      <p v-else-if="environments === null" role="status">{{ text.loading }}</p>
      <EmptyState v-else-if="environments.length === 0" :title="emptyText.environments.title">
        {{ emptyText.environments.why }}
      </EmptyState>
      <template v-else-if="route.screen === 'overview'">
        <p v-if="projects.length === 0 || environments.length <= 1">
          <!-- The compiler drops a space that ends an element: it is in the text. -->
          {{ projects.length === 0 ? `${text.firstSteps} ` : "" }}<a class="inline" :href="href('welcome')">{{ text.welcome }}</a>
        </p>
        <OverviewScreen
          :client="client"
          :environments="environments"
          :issues="issues"
          :orchestrators="orchestrators"
          :tasks="tasks"
        />
      </template>
      <template v-else-if="route.screen === 'add-environment'">
        <EnvironmentsScreen :client="client" :environments="environments" />
      </template>
      <ApprovalsScreen v-else-if="route.screen === 'approvals'" :client="client" />
      <LinkGithubScreen v-else-if="route.screen === 'link-github'" :client="client" />
      <ProjectsScreen
        v-else-if="route.screen === 'new-project'"
        :client="client"
        :environments="environments"
        :projects="linkedProjects"
        :rules="rules"
        :issues="issues"
      />
      <template v-else-if="route.screen === 'deployment'">
        <DeploymentScreen
          v-if="deployment"
          :key="route.item ?? ''"
          :client="client"
          :environment="deployment.environment"
          :repository="deployment.repository"
        />
        <p v-else>{{ deployText.unknown }}</p>
      </template>
      <template v-else-if="route.screen === 'brief'">
        <BriefScreen v-if="brief" :key="brief" :client="client" :repository="brief" @leave="leave" />
        <p v-else>{{ briefText.unknown }}</p>
      </template>
      <template v-else-if="route.screen === 'groups' || route.screen === 'new-group'">
        <GroupsScreen v-if="group === null" :groups="groups" :projects="linkedProjects" />
        <GroupScreen
          v-else
          :key="group"
          :client="client"
          :environments="environments"
          :group="groups.find((g) => g.name === group) ?? null"
          :projects="linkedProjects"
        />
      </template>
      <NotificationsScreen
        v-else-if="route.screen === 'notifications'"
        :client="client"
        :news="news"
        :missing="notices?.missing ?? []"
      />
      <RunnersScreen v-else-if="route.screen === 'runners'" :client="client" :environments="environments" />
      <template v-else-if="route.screen === 'workspaces'">
        <WorkspacesScreen v-if="route.item === null || newWorkspace" :client="client" :environments="environments" />
        <WorkspaceScreen
          v-else-if="workspace"
          :key="`${route.item}/${route.part}`"
          :client="client"
          v-bind="workspace"
          :environments="environments"
          :tasks="tasks"
          :part="route.part"
        />
        <template v-else>
          <p>{{ text.unknownWorkspace }}</p>
        </template>
      </template>
      <template v-else-if="route.screen === 'projects'">
        <ProjectsScreen
          v-if="route.item === null"
          :client="client"
          :environments="environments"
          :projects="linkedProjects"
          :rules="rules"
          :issues="issues"
        />
        <ProjectScreen
          v-else-if="project"
          :key="project.id"
          :client="client"
          :project="project"
          :orchestrators="orchestrators"
          :rules="rules"
          :part="route.part"
          :configuration="configuration"
          :groups="groups.map((g) => g.name)"
          @read="readIssues"
        />
        <template v-else>
          <p>{{ text.unknownProject }}</p>
        </template>
      </template>
      <OrchestratorScreen
        v-else-if="route.screen === 'orchestrator'"
        :client="client"
        :environments="environments"
        :orchestrators="orchestrators"
        :tasks="tasks"
        :tab="route.item"
        @turn="turn"
      />
      <ActivityScreen v-else-if="route.screen === 'activity'" :client="client" />
      <JournalScreen
        v-else-if="route.screen === 'journal'"
        :client="client"
        :environments="environments"
        :rules="rules?.items ?? []"
        :tasks="tasks.items"
      />
      <RulesScreen
        v-else-if="route.screen === 'rules'"
        :client="client"
        :projects="linkedProjects"
        :rules="rules"
        :orchestrators="orchestrators"
        :tasks="tasks.items"
        :item="route.item"
      />
      <ConfigurationScreen
        v-else-if="route.screen === 'configuration' && configuration"
        :client="client"
        :configuration="configuration"
        :environments="environments"
        :orchestrators="orchestrators"
        :running="tasks.items.filter((t) => t.task.state === 'running').length"
        :waiting="issues.length"
        :save="save"
        :test="testProviders"
        :item="route.item"
      />
      <template v-else-if="route.screen === 'tasks'">
        <TasksScreen v-if="route.item === null || newTask" :tasks="tasks" :environments="environments" />
        <TaskScreen
          v-else-if="task"
          :key="route.item"
          :client="client"
          :tracked="task"
          :environments="environments"
        />
        <template v-else>
          <p>{{ text.unknownTask }}</p>
        </template>
      </template>
      <EnvironmentsScreen v-else-if="route.item === null" :client="client" :environments="environments" />
      <EnvironmentScreen
        v-else-if="environment"
        :key="`${environment.name}/${route.part}`"
        :part="route.part"
        :client="client"
        :environments="environments"
        :environment="environment"
        :tasks="tasks.items"
        :orchestrators="orchestrators ?? []"
      />
      <template v-else>
        <p>{{ text.unknownEnvironment }}</p>
      </template>
      <FormDialog v-if="creating && environments" :key="creating.list" :title="creating.title" @close="leave">
        <NewWorkspaceScreen v-if="creating.list === 'workspaces'" :client="client" :environments="environments" />
        <NewTaskScreen
          v-else-if="creating.list === 'tasks'"
          :client="client"
          :orchestrators="orchestrators"
          :projects="linkedProjects"
          :configuration="configuration"
        />
        <EditGroupScreen
          v-else-if="creating.list === 'groups'"
          :key="creating.item ?? ''"
          :client="client"
          :group="groups.find((g) => g.name === creating?.item) ?? null"
          :groups="groups"
          :projects="linkedProjects"
        />
        <NewProjectScreen
          v-else-if="creating.list === 'projects'"
          :key="route.item ?? ''"
          :client="client"
          :environments="environments"
          :repository="route.item"
        />
        <AddEnvironmentScreen v-else :client="client" />
      </FormDialog>
    </main>
    </div>
  </div>
  <StatusBar
    v-if="environments"
    :client="client"
    :environments="environments"
    :tasks="tasks.items"
    :version="configuration?.version ?? null"
  />
  </template>
  <HelpPanel
    v-if="helped"
    :client="client"
    :place="helped"
    :version="configuration?.version ?? null"
    :full="route.screen !== 'welcome'"
    @go="openHelp"
    @close="closeHelp"
    @section="helpInSection"
  />
  <ZoomNote :zoom="zoom" :shown="zoomSaid" />
  <CommandPalette v-model:open="palette" :entries="entries" />
</template>
