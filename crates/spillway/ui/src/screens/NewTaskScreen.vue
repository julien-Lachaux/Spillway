<script setup lang="ts">
import { computed, reactive, ref, useId } from "vue";

import SelectBox from "../components/SelectBox.vue";
import { usePerform } from "../actions";
import type { DataClient } from "../data/client";
import values from "../data/task-values.json";
import type { Orchestrator } from "../data/types";
import type { Project } from "../model";
import { href } from "../route";
import { levelName, taskType, text } from "../strings";

const props = defineProps<{
  client: DataClient;
  orchestrators: Orchestrator[];
  projects: Project[];
}>();

/** Each project of an orchestrator that runs: only it can take a task. */
const targets = computed(() =>
  props.orchestrators
    .filter((o) => o.state === "running")
    .flatMap((o) => o.projects.map((project) => ({ orchestrator: o.environment, project }))),
);
const form = reactive({
  target: 0,
  title: "",
  type: "code",
  instructions: "",
  level: 2,
  agent: values.agents[0]!,
  language: "",
  environment: "",
});
const target = computed(() => targets.value[form.target]);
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
  const to = target.value;
  if (!to || busy.value) return;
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
  <p><a :href="href('tasks')">{{ text.allTasks }}</a></p>
  <p v-if="targets.length === 0" class="detail">{{ text.noTaskTarget }}</p>
  <form v-else class="form" @submit.prevent="create">
    <label :for="`${id}-target`">{{ text.project }}</label>
    <SelectBox
      :id="`${id}-target`"
      v-model="form.target"
      :options="targets.map((one, index) => ({ value: index, label: text.targetName(one.project, one.orchestrator) }))"
    />

    <label :for="`${id}-title`">{{ text.taskTitle }}</label>
    <input :id="`${id}-title`" v-model="form.title" type="text" required maxlength="200" pattern=".*\S.*" />

    <label :for="`${id}-instructions`">{{ text.instructions }}</label>
    <textarea :id="`${id}-instructions`" v-model="form.instructions" rows="6" required maxlength="16000"></textarea>

    <label :for="`${id}-type`">{{ text.taskTypeLabel }}</label>
    <SelectBox
      :id="`${id}-type`"
      v-model="form.type"
      :options="values.types.map((type) => ({ value: type, label: taskType[type] ?? type }))"
    />

    <label :for="`${id}-level`">{{ text.level }}</label>
    <SelectBox
      :id="`${id}-level`"
      v-model="form.level"
      :aria-describedby="`${id}-level-hint`"
      :options="levelName.map((label, index) => ({ value: index + 1, label }))"
    />
    <p :id="`${id}-level-hint`" class="detail">{{ text.levelHint }}</p>

    <label :for="`${id}-agent`">{{ text.agent }}</label>
    <SelectBox
      :id="`${id}-agent`"
      v-model="form.agent"
      :options="values.agents.map((agent) => ({ value: agent, label: agent }))"
    />

    <label :for="`${id}-language`">{{ text.language }}</label>
    <input :id="`${id}-language`" v-model="form.language" type="text" maxlength="32" />

    <label :for="`${id}-environment`">{{ text.executionEnvironment }}</label>
    <SelectBox
      :id="`${id}-environment`"
      v-model="form.environment"
      :options="[{ value: '', label: text.automatic }, ...environments.map((name) => ({ value: name, label: name }))]"
    />

    <p><button type="submit" class="primary" :aria-disabled="busy">{{ text.createTask }}</button></p>
    <p v-if="failure" role="alert" class="reason">{{ text.actionFailed(failure) }}</p>
  </form>
</template>
