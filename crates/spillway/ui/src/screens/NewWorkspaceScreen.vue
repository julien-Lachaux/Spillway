<script setup lang="ts">
import { computed, reactive, ref, useId, watch } from "vue";

import SelectBox from "../components/SelectBox.vue";
import { usePerform } from "../actions";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot } from "../data/types";
import { hasRole } from "../model";
import { href } from "../route";
import { formText, text } from "../strings";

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
const projects = computed(() =>
  [...new Set(targets.value.flatMap((e) => e.repositories.map((r) => r.project)))],
);
/** The project chosen can still be started somewhere. */
const known = computed(() => projects.value.includes(form.project));
/** Where the project is cloned. */
const places = computed(() =>
  targets.value.filter((e) => e.repositories.some((r) => r.project === form.project)),
);
const hasSlot = (e: (typeof targets.value)[number]) => {
  const limit = e.info?.limits.max_workspaces;
  return limit === undefined || !e.workspaces || e.workspaces.length < limit;
};
const target = computed(() => places.value.find((e) => e.name === form.environment));
/** The first with a free slot, unless the one shown has the project too. */
function propose(): void {
  if (!target.value) form.environment = (places.value.find(hasSlot) ?? places.value[0])?.name ?? "";
}
function choose(project: string): void {
  form.project = project;
  propose();
}
// The environments are read again while the form is filled: what is shown is kept by name, and
// never replaced by another project or another environment.
watch(targets, () => form.project || choose(projects.value[0] ?? ""), { immediate: true });
const slots = (e: (typeof targets.value)[number]) =>
  formText.slots(e.name, e.workspaces?.length ?? null, e.info?.limits.max_workspaces ?? null);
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
  if (busy.value) return;
  const environment = target.value?.name;
  if (!environment) {
    document.getElementById(`${id}-${known.value ? "environment" : "project"}`)?.focus();
    return;
  }
  busy.value = true;
  failure.value = null;
  try {
    let slug = "";
    await perform(async () => {
      slug = await props.client.startWorkspace({
        environment,
        project: form.project,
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
  <p v-if="targets.length === 0" class="detail">{{ text.noWorkspaceTarget }}</p>
  <form v-else class="form" @submit.prevent="create">
    <p class="detail">{{ formText.workspaceLead }}</p>
    <label :for="`${id}-project`">{{ text.project }}</label>
    <SelectBox
      :id="`${id}-project`"
      :model-value="form.project"
      :aria-invalid="!known"
      :aria-describedby="known ? undefined : `${id}-project-gone`"
      :options="projects.map((name) => ({ value: name, label: name }))"
      @update:model-value="choose"
    />
    <p v-if="!known" :id="`${id}-project-gone`" role="alert" class="reason">{{ text.workspaceProjectGone }}</p>

    <label :for="`${id}-environment`">{{ text.environmentColumn }}</label>
    <SelectBox
      :id="`${id}-environment`"
      :model-value="form.environment"
      :aria-invalid="known && !target"
      :aria-describedby="known && !target ? `${id}-environment-gone` : undefined"
      :options="places.map((one) => ({ value: one.name, label: slots(one) }))"
      @update:model-value="form.environment = $event"
    />
    <p v-if="known && !target" :id="`${id}-environment-gone`" role="alert" class="reason">{{ text.workspaceEnvironmentGone }}</p>
    <p v-if="full" class="reason">{{ full }}</p>

    <label :for="`${id}-branch`">{{ text.branchName }}</label>
    <input :id="`${id}-branch`" v-model="form.branch" type="text" required maxlength="200" pattern="\S+" :placeholder="formText.branchPlaceholder" :aria-describedby="`${id}-branch-hint`" />
    <p :id="`${id}-branch-hint`" class="detail">{{ formText.branchHint }}</p>

    <label :for="`${id}-base`">{{ text.baseBranch }}</label>
    <input :id="`${id}-base`" v-model="form.base" type="text" maxlength="200" :aria-describedby="`${id}-base-hint`" />
    <p :id="`${id}-base-hint`" class="detail">{{ text.baseHint }}</p>

    <p><button type="submit" class="primary" :aria-disabled="busy">{{ text.create }}</button></p>
    <p role="status" class="detail">{{ busy ? text.creating : "" }}</p>
    <p v-if="failure" role="alert" class="reason">{{ text.actionFailed(failure) }}</p>
  </form>
</template>
