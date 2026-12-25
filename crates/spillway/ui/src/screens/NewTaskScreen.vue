<script setup lang="ts">
import { computed, reactive, ref, useId } from "vue";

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
    <select :id="`${id}-target`" v-model="form.target">
      <option v-for="(one, index) in targets" :key="`${one.orchestrator}/${one.project}`" :value="index">
        {{ text.targetName(one.project, one.orchestrator) }}
      </option>
    </select>

    <label :for="`${id}-title`">{{ text.taskTitle }}</label>
    <input :id="`${id}-title`" v-model="form.title" type="text" required maxlength="200" pattern=".*\S.*" />

    <label :for="`${id}-instructions`">{{ text.instructions }}</label>
    <textarea :id="`${id}-instructions`" v-model="form.instructions" rows="6" required maxlength="16000"></textarea>

    <label :for="`${id}-type`">{{ text.taskTypeLabel }}</label>
    <select :id="`${id}-type`" v-model="form.type">
      <option v-for="type in values.types" :key="type" :value="type">{{ taskType[type] ?? type }}</option>
    </select>

    <label :for="`${id}-level`">{{ text.level }}</label>
    <select :id="`${id}-level`" v-model="form.level" :aria-describedby="`${id}-level-hint`">
      <option v-for="(label, index) in levelName" :key="label" :value="index + 1">{{ label }}</option>
    </select>
    <p :id="`${id}-level-hint`" class="detail">{{ text.levelHint }}</p>

    <label :for="`${id}-agent`">{{ text.agent }}</label>
    <select :id="`${id}-agent`" v-model="form.agent">
      <option v-for="agent in values.agents" :key="agent" :value="agent">{{ agent }}</option>
    </select>

    <label :for="`${id}-language`">{{ text.language }}</label>
    <input :id="`${id}-language`" v-model="form.language" type="text" maxlength="32" />

    <label :for="`${id}-environment`">{{ text.executionEnvironment }}</label>
    <select :id="`${id}-environment`" v-model="form.environment">
      <option value="">{{ text.automatic }}</option>
      <option v-for="name in environments" :key="name" :value="name">{{ name }}</option>
    </select>

    <p><button type="submit" class="primary" :aria-disabled="busy">{{ text.createTask }}</button></p>
    <p v-if="failure" role="alert" class="reason">{{ text.actionFailed(failure) }}</p>
  </form>
</template>
