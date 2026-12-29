<script setup lang="ts">
import { computed, nextTick, reactive, ref, useId, watch } from "vue";

import BaseButton from "../components/BaseButton.vue";
import CheckBox from "../components/CheckBox.vue";
import DialogAction from "../components/DialogAction.vue";
import FormField from "../components/FormField.vue";
import BaseBanner from "../components/BaseBanner.vue";
import EmptyState from "../components/EmptyState.vue";
import TaskReadiness from "../components/TaskReadiness.vue";
import LevelApproval from "../components/LevelApproval.vue";
import LevelModels from "../components/LevelModels.vue";
import SelectBox from "../components/SelectBox.vue";
import { usePerform } from "../actions";
import { useSshAgent } from "../approvals";
import FailureNote from "../components/FailureNote.vue";
import TextInput from "../components/TextInput.vue";
import { explain, type Explained } from "../failure";
import type { DataClient } from "../data/client";
import values from "../data/task-values.json";
import type { Configuration, Orchestrator } from "../data/types";
import { useLoad } from "../load";
import { topByDefault, topOf, useMatrix } from "../matrix";
import { cardId, projectNamed, repositoryOf, type Project } from "../model";
import { lacksRunner, levelReached, refusesTop, testsHere } from "../readiness";
import { href } from "../route";
import { formText, levelName, levelText, projectFormText, readyText, taskType, text, trustText } from "../strings";
import { placesOf } from "../trust";

const props = defineProps<{
  client: DataClient;
  /** `null`: they could not be read. */
  orchestrators: Orchestrator[] | null;
  projects: Project[];
  /** `null` until it is read. */
  configuration: Configuration | null;
}>();

/** Each project of an orchestrator that runs: only it can take a task. */
const targets = computed(() =>
  (props.orchestrators ?? [])
    .filter((o) => o.state === "running")
    .flatMap((o) =>
      o.projects.map((project) => ({ key: `${o.environment} ${project}`, orchestrator: o.environment, project })),
    ),
);
const form = reactive({
  target: "",
  title: "",
  type: "code",
  instructions: "",
  level: 2,
  agent: values.agents[0]!,
  language: "",
  card: "",
  list: "",
  approveNow: false,
});
// The first one until another is chosen. The list is read again while the form is filled: what is
// shown is kept by name, and never replaced by another project.
watch(targets, (all) => (form.target ||= all[0]?.key ?? ""), { immediate: true });
const target = computed(() => targets.value.find((one) => one.key === form.target));
/** Where the project is cloned; the orchestrator checks its own list. */
const project = computed(() => projectNamed(props.projects, target.value?.project ?? ""));
const environments = computed(() => project.value?.clones.map((c) => c.environment.name) ?? []);
/** What the operator chose for this project; `null`: nothing yet. */
const chosen = ref<string | null>(null);
watch(
  () => form.target,
  () => (chosen.value = null),
);
/** Until a choice is made, the preferred environment, whenever it or the clones are read. */
const environment = computed({
  get: () => {
    if (chosen.value !== null) return chosen.value;
    const preferred = props.configuration?.defaults?.execution ?? "";
    return environments.value.includes(preferred) ? preferred : "";
  },
  set: (value: string) => (chosen.value = value),
});
const id = useId();

/** The project whose missing steps are shown while none can take a task. */
const awaited = ref("");
watch(
  () => props.projects,
  (all) => {
    if (!all.some((p) => p.id === awaited.value)) awaited.value = all[0]?.id ?? "";
  },
  { immediate: true },
);
const looked = computed(() => (target.value ? project.value : (props.projects.find((p) => p.id === awaited.value) ?? null)));
const from = computed(() => {
  const clone = looked.value?.clones.find((c) => c.environment.status === "ok");
  return clone ? `${clone.environment.name}\n${clone.repository.project}` : null;
});
const agents = useLoad(async () => {
  if (from.value === null) return null;
  const [environment, name] = from.value.split("\n");
  return props.client.projectAgents(environment!, name!);
});
const mode = computed(() => agents.value?.mode ?? null);
/** Projects no running orchestrator has: they are not in the list. */
const unlisted = computed(() =>
  props.projects.filter((p) => !targets.value.some((t) => projectNamed(props.projects, t.project)?.id === p.id)),
);
/** Where the task may run. */
const places = computed(() => {
  const all = looked.value ? placesOf(looked.value) : [];
  return environment.value ? all.filter((p) => p.environment.name === environment.value) : all;
});

const matrix = useMatrix(props.client);
const top = computed(() => matrix.value ? topOf(matrix.value) : 5);
const byDefault = computed(() =>
  matrix.value && target.value ? topByDefault(matrix.value, target.value.project, form.agent) : null,
);
/** The level the task will be picked at. */
const picked = computed(() => (byDefault.value ? top.value : form.level));
/** The one it reaches when no model below has a provider. */
const reached = computed(() => {
  if (!matrix.value || !target.value) return picked.value;
  const here = props.configuration?.providers.filter((p) => places.value.some((one) => one.environment.name === p.environment));
  return levelReached(matrix.value, picked.value, target.value.project, here ?? []);
});
/** A level that waits for the operator, who may validate it with the creation. */
const askable = computed(() => !byDefault.value && form.level >= top.value);
const remote = computed(() => target.value !== undefined && target.value.orchestrator !== "local");
/** What the operator account is told on a remote orchestrator. */
const repository = computed(() =>
  repositoryOf(target.value?.project ?? "", props.projects.flatMap((p) => p.clones.map((c) => c.repository))),
);
const sshAgent = useSshAgent();
/** The task that was just created and whose validation needs the operator key. */
const asking = ref<{ orchestrator: string; id: string; title: string; repository: string; level: number } | null>(null);
const link = (orchestrator: string, task: string) => href("tasks", `${orchestrator}/${task}`);
// A validation is for what was on screen when it was ticked.
watch(
  () => [form.target, form.level, form.agent],
  () => (form.approveNow = false),
);
const failure = ref<Explained | null>(null);
/** The task exists and its validation was refused: it is not to be created again. */
const refused = ref<{ link: string; why: Explained } | null>(null);
const createdLink = ref<HTMLAnchorElement | null>(null);
const busy = ref(false);
const perform = usePerform();

async function create(): Promise<void> {
  if (busy.value || refused.value || asking.value) return;
  if (!target.value) {
    document.getElementById(`${id}-target`)?.focus();
    return;
  }
  const { orchestrator, project } = target.value;
  const to = { orchestrator, project };
  const card = form.card.trim();
  const found = card ? cardId(card) : null;
  if (card && !found) {
    failure.value = { text: formText.cardInvalid, detail: null };
    return;
  }
  const approve = askable.value && form.approveNow;
  const named = remote.value ? repository.value : null;
  busy.value = true;
  failure.value = null;
  try {
    let task = "";
    await perform(async () => {
      task = await props.client.createTask({
        ...to,
        title: form.title.trim(),
        type: form.type,
        instructions: form.instructions,
        level: form.level,
        agent: form.agent,
        ...(form.language.trim() ? { language: form.language.trim() } : {}),
        ...(environments.value.includes(environment.value) ? { environment: environment.value } : {}),
        // The card is named after its task: its own title is not read from Trello.
        ...(found ? { card: { id: found, title: form.title.trim(), list: form.list.trim() } } : {}),
      });
    }, text.taskCreated);
    const created = link(to.orchestrator, task);
    if (approve && named && !sshAgent.value) {
      asking.value = { orchestrator: to.orchestrator, id: task, title: form.title.trim(), repository: named, level: top.value };
      return;
    }
    if (approve) {
      try {
        await perform(
          () => props.client.approveTask(to.orchestrator, task, named ? { repository: named } : undefined),
          named ? levelText.recorded : text.approved,
        );
      } catch (error) {
        refused.value = { link: created, why: explain(error) };
        await nextTick();
        createdLink.value?.focus();
        return;
      }
    }
    location.hash = created;
  } catch (error) {
    failure.value = explain(error);
  } finally {
    busy.value = false;
  }
}

/** Validated or not, the task exists: its page says where it is. */
function leave(): void {
  const { orchestrator, id } = asking.value!;
  asking.value = null;
  location.hash = link(orchestrator, id);
}
</script>

<template>
  <EmptyState v-if="projects.length === 0 && targets.length === 0" :title="readyText.noProject.title">
    {{ readyText.noProject.why }}
    <template #actions><a class="btn primary" :href="href('new-project')">{{ projectFormText.createTitle }}</a></template>
  </EmptyState>
  <div v-if="targets.length === 0 && projects.length > 1" class="form">
    <FormField :label="text.project" v-slot="field">
      <SelectBox v-bind="field" v-model="awaited" :options="projects.map((p) => ({ value: p.id, label: p.id }))" />
    </FormField>
  </div>
  <TaskReadiness v-if="looked" :class="{ below: targets.length === 0 && projects.length > 1 }" :key="looked.id" :client="client" :project="looked" :orchestrators="orchestrators" :configuration="configuration" :mode="mode" :always="!target" />
  <form v-if="targets.length > 0" :id="`${id}-form`" class="form" @submit.prevent="create">
    <p class="detail">{{ formText.taskLead }}</p>
    <div class="two">
      <div class="field">
        <FormField :id="`${id}-target`" :label="text.project" :error="target ? undefined : text.taskTargetGone" v-slot="field">
          <SelectBox
            v-bind="field"
            v-model="form.target"
            :options="targets.map((one) => ({ value: one.key, label: text.targetName(one.project, one.orchestrator) }))"
          />
        </FormField>
      </div>
      <div class="field">
        <FormField :label="text.taskTypeLabel" v-slot="field">
          <SelectBox
            v-bind="field"
            v-model="form.type"
            :options="values.types.map((type) => ({ value: type, label: taskType[type] ?? type }))"
          />
        </FormField>
      </div>
    </div>

    <p v-if="unlisted.length" class="detail">
      {{ readyText.unlisted }}
      <a class="inline" :href="unlisted.length === 1 ? href('projects', unlisted[0]!.id) : href('projects')">{{ readyText.toProjects }}</a>
    </p>

    <FormField :label="text.taskTitle" v-slot="field">
      <TextInput v-bind="field" v-model="form.title" required maxlength="200" pattern=".*\S.*" :placeholder="formText.titlePlaceholder" />
    </FormField>

    <FormField :label="text.instructions" v-slot="field">
      <TextInput
        v-bind="field"
        v-model="form.instructions"
        multiline
        rows="4"
        required
        maxlength="16000"
        :placeholder="formText.instructionsPlaceholder"
      />
    </FormField>

    <div class="two">
      <div class="field">
        <FormField :label="text.level" :hint="text.levelHint" v-slot="field">
          <SelectBox
            v-bind="field"
            v-model="form.level"
            :options="levelName.map((label, index) => ({ value: index + 1, label }))"
          />
        </FormField>
      </div>
      <div class="field">
        <FormField :label="text.agent" v-slot="field">
          <SelectBox
            v-bind="field"
            v-model="form.agent"
            :options="values.agents.map((agent) => ({ value: agent, label: agent }))"
          />
        </FormField>
      </div>
    </div>

    <div v-if="target" class="level-box">
      <p v-if="byDefault">{{ levelText.byDefault[byDefault](top) }}</p>
      <p v-else-if="picked >= top">{{ levelText.topWaits(top) }}</p>
      <p v-if="askable && remote && !repository" class="detail">{{ levelText.noRepository }}</p>
      <CheckBox v-else-if="askable" v-model="form.approveNow">
        <span>{{ levelText.approveNow(top) }}</span>
      </CheckBox>
      <BaseBanner v-if="reached >= top && refusesTop(places, mode)" severity="warning">
        <p>
          <template v-if="picked < top">{{ readyText.isolateFrom(top) }}{{ " " }}</template>
          {{ readyText.isolate(top) }}
        </p>
        <p class="trust-actions"><a class="btn" :href="href('projects', project!.id)">{{ trustText.changeMode }}</a></p>
      </BaseBanner>
      <LevelModels :matrix="matrix" :level="picked" :project="target.project" />
      <p class="detail">
        {{ levelText.picked }}
        <template v-if="picked < top">{{ levelText.goesUp(picked, top) }}</template>
      </p>
    </div>

    <div class="two">
      <div class="field">
        <FormField :label="text.executionEnvironment" :hint="formText.environmentHint" v-slot="field">
          <SelectBox
            v-bind="field"
            v-model="environment"
            :options="[{ value: '', label: text.automatic }, ...environments.map((name) => ({ value: name, label: name }))]"
          />
        </FormField>
      </div>
      <div class="field">
        <FormField :label="text.language" v-slot="field">
          <TextInput v-bind="field" v-model="form.language" maxlength="32" />
        </FormField>
      </div>
    </div>

    <p v-if="lacksRunner(places)" class="detail">{{ testsHere(places) ? readyText.runner.here : readyText.runner.about }}</p>

    <div class="two">
      <div class="field">
        <FormField :label="formText.card" :hint="formText.cardHint" v-slot="field">
          <TextInput
            v-bind="field"
            v-model="form.card"
            maxlength="200"
            autocomplete="off"
            spellcheck="false"
            :placeholder="formText.cardPlaceholder"
          />
        </FormField>
      </div>
      <div v-if="form.card.trim()" class="field">
        <FormField :label="formText.cardList" v-slot="field">
          <TextInput v-bind="field" v-model="form.list" required maxlength="200" pattern=".*\S.*" />
        </FormField>
      </div>
    </div>

    <DialogAction v-if="!refused">
      <BaseButton type="submit" look="primary" :form="`${id}-form`" :unavailable="busy">{{ text.createTask }}</BaseButton>
    </DialogAction>
    <template v-if="refused">
      <p role="alert" class="reason">{{ levelText.approvalRefused }}</p>
      <p><FailureNote :failure="refused.why" /></p>
      <p><a ref="createdLink" :href="refused.link">{{ levelText.openCreated }}</a></p>
    </template>
    <p v-if="failure"><FailureNote :failure="failure" /></p>
  </form>
  <LevelApproval
    v-if="asking"
    :client="client"
    :orchestrator="asking.orchestrator"
    :task="asking"
    :level="asking.level"
    :repository="asking.repository"
    created
    @close="leave"
  />
</template>
