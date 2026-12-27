<script setup lang="ts">
import { computed, nextTick, reactive, ref, useId, watch } from "vue";

import BaseButton from "../components/BaseButton.vue";
import DialogAction from "../components/DialogAction.vue";
import LevelApproval from "../components/LevelApproval.vue";
import LevelModels from "../components/LevelModels.vue";
import SelectBox from "../components/SelectBox.vue";
import { usePerform } from "../actions";
import { useSshAgent } from "../approvals";
import FailureNote from "../components/FailureNote.vue";
import { explain, type Explained } from "../failure";
import type { DataClient } from "../data/client";
import values from "../data/task-values.json";
import type { Orchestrator } from "../data/types";
import { topByDefault, topOf, useMatrix } from "../matrix";
import { cardId, projectNamed, repositoryOf, type Project } from "../model";
import { href } from "../route";
import { formText, levelName, levelText, taskType, text } from "../strings";

const props = defineProps<{
  client: DataClient;
  orchestrators: Orchestrator[];
  projects: Project[];
  /** The environment chosen in the configuration; empty: automatic. */
  defaultEnvironment?: string;
}>();

/** Each project of an orchestrator that runs: only it can take a task. */
const targets = computed(() =>
  props.orchestrators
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
const environments = computed(
  () =>
    projectNamed(props.projects, target.value?.project ?? "")?.clones.map((c) => c.environment.name) ?? [],
);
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
    const preferred = props.defaultEnvironment ?? "";
    return environments.value.includes(preferred) ? preferred : "";
  },
  set: (value: string) => (chosen.value = value),
});
const id = useId();
const matrix = useMatrix(props.client);
const top = computed(() => matrix.value ? topOf(matrix.value) : 5);
const byDefault = computed(() =>
  matrix.value && target.value ? topByDefault(matrix.value, target.value.project, form.agent) : null,
);
/** The level the task will be picked at. */
const picked = computed(() => (byDefault.value ? top.value : form.level));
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
  <p v-if="targets.length === 0" class="detail">{{ text.noTaskTarget }}</p>
  <form v-else :id="`${id}-form`" class="form" @submit.prevent="create">
    <p class="detail">{{ formText.taskLead }}</p>
    <div class="two">
      <div class="field">
        <label :for="`${id}-target`">{{ text.project }}</label>
        <SelectBox
          :id="`${id}-target`"
          v-model="form.target"
          :aria-invalid="!target"
          :aria-describedby="target ? undefined : `${id}-target-gone`"
          :options="targets.map((one) => ({ value: one.key, label: text.targetName(one.project, one.orchestrator) }))"
        />
        <p v-if="!target" :id="`${id}-target-gone`" role="alert" class="reason">{{ text.taskTargetGone }}</p>
      </div>
      <div class="field">
        <label :for="`${id}-type`">{{ text.taskTypeLabel }}</label>
        <SelectBox
          :id="`${id}-type`"
          v-model="form.type"
          :options="values.types.map((type) => ({ value: type, label: taskType[type] ?? type }))"
        />
      </div>
    </div>

    <label :for="`${id}-title`">{{ text.taskTitle }}</label>
    <input :id="`${id}-title`" v-model="form.title" type="text" required maxlength="200" pattern=".*\S.*" :placeholder="formText.titlePlaceholder" />

    <label :for="`${id}-instructions`">{{ text.instructions }}</label>
    <textarea :id="`${id}-instructions`" v-model="form.instructions" rows="4" required maxlength="16000" :placeholder="formText.instructionsPlaceholder"></textarea>

    <div class="two">
      <div class="field">
        <label :for="`${id}-level`">{{ text.level }}</label>
        <SelectBox
          :id="`${id}-level`"
          v-model="form.level"
          :aria-describedby="`${id}-level-hint`"
          :options="levelName.map((label, index) => ({ value: index + 1, label }))"
        />
        <p :id="`${id}-level-hint`" class="detail">{{ text.levelHint }}</p>
      </div>
      <div class="field">
        <label :for="`${id}-agent`">{{ text.agent }}</label>
        <SelectBox
          :id="`${id}-agent`"
          v-model="form.agent"
          :options="values.agents.map((agent) => ({ value: agent, label: agent }))"
        />
      </div>
    </div>

    <div v-if="target" class="level-box">
      <p v-if="byDefault">{{ levelText.byDefault[byDefault](top) }}</p>
      <p v-else-if="picked >= top">{{ levelText.topWaits(top) }}</p>
      <p v-if="askable && remote && !repository" class="detail">{{ levelText.noRepository }}</p>
      <label v-else-if="askable" class="check">
        <input v-model="form.approveNow" type="checkbox" />
        <span>{{ levelText.approveNow(top) }}</span>
      </label>
      <LevelModels :matrix="matrix" :level="picked" :project="target.project" />
      <p class="detail">
        {{ levelText.picked }}
        <template v-if="picked < top">{{ levelText.goesUp(picked, top) }}</template>
      </p>
    </div>

    <div class="two">
      <div class="field">
        <label :for="`${id}-environment`">{{ text.executionEnvironment }}</label>
        <SelectBox
          :id="`${id}-environment`"
          v-model="environment"
          :aria-describedby="`${id}-environment-hint`"
          :options="[{ value: '', label: text.automatic }, ...environments.map((name) => ({ value: name, label: name }))]"
        />
        <p :id="`${id}-environment-hint`" class="detail">{{ formText.environmentHint }}</p>
      </div>
      <div class="field">
        <label :for="`${id}-language`">{{ text.language }}</label>
        <input :id="`${id}-language`" v-model="form.language" type="text" maxlength="32" />
      </div>
    </div>

    <div class="two">
      <div class="field">
        <label :for="`${id}-card`">{{ formText.card }}</label>
        <input :id="`${id}-card`" v-model="form.card" type="text" maxlength="200" autocomplete="off" spellcheck="false" :placeholder="formText.cardPlaceholder" :aria-describedby="`${id}-card-hint`" />
        <p :id="`${id}-card-hint`" class="detail">{{ formText.cardHint }}</p>
      </div>
      <div v-if="form.card.trim()" class="field">
        <label :for="`${id}-list`">{{ formText.cardList }}</label>
        <input :id="`${id}-list`" v-model="form.list" type="text" required maxlength="200" pattern=".*\S.*" />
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
