<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, provide, ref, shallowRef, useTemplateRef, watch } from "vue";

import { performKey } from "./actions";
import { helpKey } from "./documentation/help";
import HelpPanel from "./documentation/HelpPanel.vue";
import { language, pageOf, pagesOf, translate, type Place as Topic } from "./documentation/pages";
import { helpFor, topicOf } from "./documentation/topics";
import CommandPalette, { type Entry } from "./components/CommandPalette.vue";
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
import LinkGithubScreen from "./screens/LinkGithubScreen.vue";
import NewProjectScreen from "./screens/NewProjectScreen.vue";
import ConfigurationScreen from "./screens/ConfigurationScreen.vue";
import JournalScreen from "./screens/JournalScreen.vue";
import OrchestratorScreen from "./screens/OrchestratorScreen.vue";
import TaskScreen from "./screens/TaskScreen.vue";
import TasksScreen from "./screens/TasksScreen.vue";
import { useShortcuts } from "./shortcuts";
import GroupScreen from "./screens/GroupScreen.vue";
import GroupsScreen from "./screens/GroupsScreen.vue";
import NewTaskScreen from "./screens/NewTaskScreen.vue";
import NewWorkspaceScreen from "./screens/NewWorkspaceScreen.vue";
import NotificationsScreen from "./screens/NotificationsScreen.vue";
import WelcomeScreen from "./screens/WelcomeScreen.vue";
import { keysOf, type Action } from "./keys";
import DocumentationScreen from "./screens/DocumentationScreen.vue";
import EnvironmentScreen from "./screens/EnvironmentScreen.vue";
import EnvironmentsScreen from "./screens/EnvironmentsScreen.vue";
import { environmentName, linked, ownThresholdsKey, thresholds, thresholdsKey } from "./model";
import OverviewScreen from "./screens/OverviewScreen.vue";
import ProjectScreen from "./screens/ProjectScreen.vue";
import ProjectsScreen from "./screens/ProjectsScreen.vue";
import RulesScreen from "./screens/RulesScreen.vue";
import RunnersScreen from "./screens/RunnersScreen.vue";
import WorkspaceScreen from "./screens/WorkspaceScreen.vue";
import WorkspacesScreen from "./screens/WorkspacesScreen.vue";
import { text, wizardText } from "./strings";
import { useToasts } from "./toasts";

const props = defineProps<{ client: DataClient }>();

const placeTitles = {
  welcome: text.welcome,
  "add-environment": text.addEnvironment,
  "link-github": text.linkGithub,
  "new-project": text.newProject,
};

const environments = shallowRef<EnvironmentSnapshot[] | null>(null);
const issues = shallowRef<Issue[]>([]);
const projects = shallowRef<ProjectGroup[]>([]);
const tasks = shallowRef<Collected<TrackedTask>>({ items: [], missing: [] });
const configuration = shallowRef<Configuration | null>(null);
const orchestrators = shallowRef<Orchestrator[] | null>(null);
const rules = shallowRef<Collected<ProjectRules> | null>(null);
const failed = ref(false);
const palette = ref(false);
const route = useRoute();
const depth = useHistory();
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
    ? (linkedProjects.value.find((p) => p.id === route.value.item) ?? null)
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
const group = computed(() => (route.value.screen === "groups" ? route.value.item : null));
const title = computed(
  () =>
    environment.value?.name ??
    project.value?.id ??
    workspace.value?.workspace.branch ??
    task.value?.task.title ??
    group.value ??
    (newTask.value
      ? text.newTask
      : newWorkspace.value
        ? text.newWorkspace
        : route.value.screen === "welcome"
          ? wizardText.title
          : (placeTitles[route.value.screen as keyof typeof placeTitles] ??
            text.sections[route.value.screen as Screen])),
);
/** The creation form shown, over the list it adds to. */
const creating = computed(() => {
  if (newWorkspace.value) return { list: "workspaces" as const, title: text.newWorkspace };
  if (newTask.value) return { list: "tasks" as const, title: text.newTask };
  if (route.value.screen === "add-environment") {
    return { list: "environments" as const, title: text.addEnvironment };
  }
  return null;
});
/** The title of the page: under a form, the one of its list. */
const pageTitle = computed(() =>
  creating.value ? text.sections[creating.value.list] : title.value,
);
/** Leaves a form for where it was opened from. */
function leave(): void {
  if (depth.value > 0) history.back();
  else if (creating.value) replace(href(creating.value.list));
}
/** Where the screens outside the sections belong. */
const placeParents: Record<Exclude<Place, Screen>, Screen> = {
  welcome: "overview",
  "add-environment": "environments",
  "link-github": "configuration",
  "new-project": "projects",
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
  if (creating.value) return null;
  const { screen, item } = route.value;
  const section = (places as readonly string[]).includes(screen)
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
const unread = computed(() => issues.value.filter((i) => !i.read).length);
const keys = computed(() => keysOf(configuration.value?.shortcuts ?? {}));
/** The section of the sidebar the screen belongs to. */
const current = computed(() =>
  route.value.screen === "tasks"
    ? "orchestrator"
    : route.value.screen === "add-environment"
      ? "environments"
      : route.value.screen,
);
/** The keys of a section, shown beside it while the shortcuts are on. */
const hint = (action: Action) => {
  const key = keys.value[action];
  if (!configuration.value?.shortcuts_enabled || !key) return undefined;
  return action.startsWith("go:") ? `g ${key}` : key;
};
/** What the palette reaches. */
const entries = computed<Entry[]>(() => [
  ...screens.map((s) => ({
    label: text.goEntry(text.sections[s]),
    href: href(s),
    keys: (sections as string[]).includes(s) ? hint(`go:${s}` as Action) : undefined,
  })),
  { label: text.newTask, href: href("tasks", "new"), keys: hint("task-new") },
  { label: text.newWorkspace, href: href("workspaces", "new"), keys: hint("workspace-new") },
  ...places.map((p) => ({ label: placeTitles[p], href: href(p) })),
  { label: text.shortcutsTitle, href: href("configuration", SHORTCUTS) },
  ...pagesOf(language.value).map((p) => ({ label: text.documentationEntry(p.title), href: href("docs", p.name) })),
  ...(environments.value ?? []).flatMap((e) =>
    e.name === null ? [] : [{ label: text.environmentEntry(e.name), href: href("environments", e.name) }],
  ),
  ...projects.value.map((p) => ({ label: text.projectEntry(p.id), href: href("projects", p.id) })),
  ...(environments.value ?? []).flatMap((e) =>
    (e.workspaces ?? []).map((w) => ({
      label: text.workspaceEntry(w.slug, environmentName(e)),
      href: href("workspaces", `${e.name}/${w.slug}`),
    })),
  ),
  ...tasks.value.items.map((t) => ({
    label: text.taskEntry(t.task.title),
    href: href("tasks", `${t.orchestrator}/${t.task.id}`),
  })),
]);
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

/** Until the first screen is shown: only then may the first launch open. */
let starting = true;

async function load(): Promise<void> {
  failed.value = false;
  try {
    const [all, waiting, grouped, tracked, settings, processes, reactions] = await Promise.all([
      props.client.listEnvironments(),
      props.client.attention(),
      props.client.projects(),
      props.client.tasks(),
      props.client.configuration(),
      props.client.orchestrators().catch(() => null),
      props.client.rules().catch(() => null),
    ]);
    rules.value = reactions;
    orchestrators.value = processes;
    tasks.value = tracked;
    configuration.value = settings;
    issues.value = waiting;
    projects.value = grouped;
    environments.value = all;
    // A workstation where nothing is set up yet, opened on its first screen.
    const fresh = !settings.welcome.closed && all.length <= 1 && grouped.length === 0;
    if (starting && fresh && ["", "#/overview"].includes(location.hash)) replace(href("welcome"));
    starting = false;
  } catch {
    failed.value = true;
  }
}

async function save(change: Partial<Settings>): Promise<void> {
  configuration.value = await props.client.saveConfiguration(change);
  // The thresholds change what needs attention.
  if (change.thresholds || change.environment_thresholds) issues.value = await props.client.attention();
}
async function testProviders(): Promise<void> {
  configuration.value = await props.client.testProviders();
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
provide(performKey, async (action, done) => {
  const from = location.hash;
  // A failed action may have changed something: read again in both cases.
  try {
    await action();
  } catch (error) {
    // The screen that asked shows why; once left, nothing else would.
    if (location.hash !== from) {
      show("error", text.actionFailed(error instanceof Error ? error.message : String(error)));
    }
    throw error;
  } finally {
    await load();
  }
  if (done) show("ok", done);
  await nextTick();
  // What had the focus may be gone with what the action removed.
  if (!document.activeElement || document.activeElement === document.body) heading.value?.focus();
});

function dismiss(id: number, byHand: boolean): void {
  close(id);
  // The button that closed it is gone.
  if (byHand) heading.value?.focus();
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
  if (event.key !== "Escape" || event.defaultPrevented || helped.value === null) return;
  const above = "[role=dialog], [role=alertdialog], [role=listbox], [role=menu], .row-menu[open], .key-form";
  if (!document.querySelector(above)) void closeHelp();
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

onMounted(load);
useShortcuts({
  enabled: () => configuration.value?.shortcuts_enabled === true,
  keys: () => keys.value,
  palette: () => (palette.value = environments.value !== null),
  help,
  contextHelp: toggleHelp,
});
const windowTitle = computed(() =>
  route.value.screen === "docs"
    ? `${pageOf(language.value, topic.value.page)?.title} · ${title.value}`
    : title.value,
);
watch(windowTitle, (value) => (document.title = `${value} · Spillway`), { immediate: true });
watch(route, async () => {
  await nextTick();
  // A new screen starts at its top.
  if (content.value) content.value.scrollTop = 0;
  arrive();
});
</script>

<template>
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
  <template v-else>
  <a class="skip" href="#content" @click.prevent="content?.focus()">{{ text.skip }}</a>
  <div class="shell">
    <nav class="sidebar" :aria-label="text.sectionsLabel">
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
      <button type="button" class="search" :title="text.search" aria-keyshortcuts="Control+K" @click="palette = environments !== null">
        <SectionIcon screen="search" />
        <span class="label">{{ text.search }}</span> <kbd aria-hidden="true">{{ text.searchKeys }}</kbd>
      </button>
    </nav>
    <div class="column">
    <TopBar :client="client" :issues="issues" :back="depth > 0" :parent="parent" :help="route.screen === 'docs' || route.screen === 'welcome' ? null : helped !== null" @help="toggleHelp" />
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
        <button type="button" @click="load">{{ text.retry }}</button>
      </div>
      <p v-else-if="environments === null" role="status">{{ text.loading }}</p>
      <p v-else-if="environments.length === 0">{{ text.none }}</p>
      <template v-else-if="route.screen === 'overview'">
        <p v-if="projects.length === 0 || environments.length <= 1">
          <template v-if="projects.length === 0">{{ text.firstSteps }} </template><a class="inline" :href="href('welcome')">{{ text.welcome }}</a>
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
        <EnvironmentsScreen :environments="environments" />
      </template>
      <LinkGithubScreen v-else-if="route.screen === 'link-github'" :client="client" />
      <NewProjectScreen
        v-else-if="route.screen === 'new-project'"
        :key="route.item ?? ''"
        :repository="route.item"
        :client="client"
        :environments="environments"
      />
      <template v-else-if="route.screen === 'groups'">
        <GroupsScreen v-if="group === null" :projects="linkedProjects" />
        <GroupScreen v-else :key="group" :group="group" :projects="linkedProjects" />
      </template>
      <NotificationsScreen
        v-else-if="route.screen === 'notifications'"
        :client="client"
        :issues="issues"
      />
      <RunnersScreen v-else-if="route.screen === 'runners'" :client="client" :environments="environments" />
      <template v-else-if="route.screen === 'workspaces'">
        <WorkspacesScreen v-if="route.item === null || newWorkspace" :client="client" :environments="environments" />
        <WorkspaceScreen
          v-else-if="workspace"
          :key="`${route.item}/${route.part}`"
          :client="client"
          v-bind="workspace"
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
          :environments="environments"
          :projects="linkedProjects"
          :rules="rules"
        />
        <ProjectScreen
          v-else-if="project"
          :key="project.id"
          :client="client"
          :project="project"
          :orchestrators="orchestrators"
          :rules="rules"
          :part="route.part"
          :version="configuration?.version ?? null"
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
      />
      <ActivityScreen v-else-if="route.screen === 'activity'" :client="client" />
      <JournalScreen v-else-if="route.screen === 'journal'" :client="client" :tasks="tasks.items" />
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
      <EnvironmentsScreen v-else-if="route.item === null" :environments="environments" />
      <EnvironmentScreen
        v-else-if="environment"
        :key="`${environment.name}/${route.part}`"
        :part="route.part"
        :client="client"
        :environments="environments"
        :environment="environment"
        :tasks="tasks.items"
      />
      <template v-else>
        <p>{{ text.unknownEnvironment }}</p>
      </template>
      <FormDialog v-if="creating && environments" :key="creating.list" :title="creating.title" @close="leave">
        <NewWorkspaceScreen v-if="creating.list === 'workspaces'" :client="client" :environments="environments" />
        <NewTaskScreen
          v-else-if="creating.list === 'tasks'"
          :client="client"
          :orchestrators="orchestrators ?? []"
          :projects="linkedProjects"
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
  <CommandPalette v-model:open="palette" :entries="entries" />
</template>
