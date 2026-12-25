<script setup lang="ts">
import { computed, reactive, ref, useId } from "vue";

import { usePerform } from "../actions";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot } from "../data/types";
import { hasRole } from "../model";
import { href } from "../route";
import { text } from "../strings";

const props = defineProps<{ client: DataClient; environments: EnvironmentSnapshot[] }>();

/** The `dev` environments that answer and have a clone to start from. */
const targets = computed(() =>
  props.environments.flatMap((e) =>
    e.name !== null && e.status === "ok" && hasRole(e, "dev") && e.repositories?.length
      ? [{ ...e, name: e.name, repositories: e.repositories }]
      : [],
  ),
);
const form = reactive({ environment: "", project: "", branch: "", base: "" });
const target = computed(
  () => targets.value.find((e) => e.name === form.environment) ?? targets.value[0],
);
const projects = computed(() => target.value?.repositories.map((r) => r.project) ?? []);
const project = computed(() =>
  projects.value.includes(form.project) ? form.project : projects.value[0],
);
/** Shown before asking: the environment is the one that refuses. */
const full = computed(() => {
  const used = target.value?.workspaces?.length;
  const limit = target.value?.info?.limits.max_workspaces;
  return used !== undefined && limit !== undefined && used >= limit
    ? text.full(used, limit)
    : null;
});
const id = useId();
const failure = ref<string | null>(null);
const busy = ref(false);
const perform = usePerform();

async function create(): Promise<void> {
  const environment = target.value?.name;
  if (!environment || !project.value || busy.value) return;
  busy.value = true;
  failure.value = null;
  try {
    let slug = "";
    await perform(async () => {
      slug = await props.client.startWorkspace({
        environment,
        project: project.value!,
        branch: form.branch.trim(),
        ...(form.base.trim() ? { base: form.base.trim() } : {}),
      });
    }, text.workspaceCreated);
    location.hash = href("workspaces", `${environment}/${slug}`);
  } catch (error) {
    failure.value = error instanceof Error ? error.message : String(error);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <p><a :href="href('workspaces')">{{ text.allWorkspaces }}</a></p>
  <p v-if="!target" class="detail">{{ text.noWorkspaceTarget }}</p>
  <form v-else class="form" @submit.prevent="create">
    <label :for="`${id}-environment`">{{ text.environmentColumn }}</label>
    <select
      :id="`${id}-environment`"
      :value="target.name"
      @change="form.environment = ($event.target as HTMLSelectElement).value"
    >
      <option v-for="one in targets" :key="one.name" :value="one.name">{{ one.name }}</option>
    </select>
    <p v-if="full" class="reason">{{ full }}</p>

    <label :for="`${id}-project`">{{ text.project }}</label>
    <select
      :id="`${id}-project`"
      :value="project"
      @change="form.project = ($event.target as HTMLSelectElement).value"
    >
      <option v-for="name in projects" :key="name" :value="name">{{ name }}</option>
    </select>

    <label :for="`${id}-branch`">{{ text.branchName }}</label>
    <input :id="`${id}-branch`" v-model="form.branch" type="text" required maxlength="200" pattern="\S+" />

    <label :for="`${id}-base`">{{ text.baseBranch }}</label>
    <input :id="`${id}-base`" v-model="form.base" type="text" maxlength="200" :aria-describedby="`${id}-base-hint`" />
    <p :id="`${id}-base-hint`" class="detail">{{ text.baseHint }}</p>

    <p><button type="submit" class="primary" :aria-disabled="busy">{{ text.create }}</button></p>
    <p role="status" class="detail">{{ busy ? text.creating : "" }}</p>
    <p v-if="failure" role="alert" class="reason">{{ text.actionFailed(failure) }}</p>
  </form>
</template>
