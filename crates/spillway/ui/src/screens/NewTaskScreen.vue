<script setup lang="ts">
import { computed, reactive, ref, useId, watch } from "vue";

import SelectBox from "../components/SelectBox.vue";
import { usePerform } from "../actions";
import type { DataClient } from "../data/client";
import values from "../data/task-values.json";
import type { Orchestrator } from "../data/types";
import { cardId, type Project } from "../model";
import { href } from "../route";
import { formText, levelName, taskType, text } from "../strings";

const props = defineProps<{
  client: DataClient;
  orchestrators: Orchestrator[];
  projects: Project[];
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
  environment: "",
  card: "",
  list: "",
});
// The first one until another is chosen. The list is read again while the form is filled: what is
// shown is kept by name, and never replaced by another project.
watch(targets, (all) => (form.target ||= all[0]?.key ?? ""), { immediate: true });
const target = computed(() => targets.value.find((one) => one.key === form.target));
/** Where the project is cloned; the orchestrator checks its own list. */
const environments = computed(
  () =>
    props.projects
      .find((p) => p.id === target.value?.project)
      ?.clones.map((c) => c.environment.name) ?? [],
);
const id = useId();
const failure = ref<string | null>(null);
const busy = ref(false);
const perform = usePerform();

async function create(): Promise<void> {
  if (busy.value) return;
  if (!target.value) {
    document.getElementById(`${id}-target`)?.focus();
    return;
  }
  const { orchestrator, project } = target.value;
  const to = { orchestrator, project };
  const card = form.card.trim();
  const found = card ? cardId(card) : null;
  if (card && !found) {
    failure.value = formText.cardInvalid;
    return;
  }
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
        ...(environments.value.includes(form.environment) ? { environment: form.environment } : {}),
        // The card is named after its task: its own title is not read from Trello.
        ...(found ? { card: { id: found, title: form.title.trim(), list: form.list.trim() } } : {}),
      });
    }, text.taskCreated);
    location.hash = href("tasks", `${to.orchestrator}/${task}`);
  } catch (error) {
    failure.value = error instanceof Error ? error.message : String(error);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <p v-if="targets.length === 0" class="detail">{{ text.noTaskTarget }}</p>
  <form v-else class="form" @submit.prevent="create">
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

    <div class="two">
      <div class="field">
        <label :for="`${id}-environment`">{{ text.executionEnvironment }}</label>
        <SelectBox
          :id="`${id}-environment`"
          v-model="form.environment"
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

    <p><button type="submit" class="primary" :aria-disabled="busy">{{ text.createTask }}</button></p>
    <p v-if="failure" role="alert" class="reason">{{ text.actionFailed(failure) }}</p>
  </form>
</template>
