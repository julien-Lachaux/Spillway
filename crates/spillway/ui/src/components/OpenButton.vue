<script setup lang="ts">
// Opening changes nothing: the data is not read again.
import { computed, ref, useId } from "vue";

import type { DataClient } from "../data/client";
import type { Workspace } from "../data/types";
import ErrorHelp from "../documentation/ErrorHelp.vue";
import { text } from "../strings";

const props = defineProps<{
  client: DataClient;
  environment: string;
  workspace: Workspace;
  /** In a row: why it cannot open is the button's tooltip, and said on click. */
  compact?: boolean;
  /** Where the button has room to say what it opens, with its accessible name. */
  wording?: { label: string; name: string };
}>();

const blocked = computed(() => {
  if (props.workspace.url === null) return text.nothingToOpen;
  return props.workspace.state === "running" ? null : text.notRunning;
});
const reasonId = useId();
const status = ref("");
const failure = ref<string | null>(null);

async function open(): Promise<void> {
  if (blocked.value) {
    if (props.compact) status.value = blocked.value;
    return;
  }
  status.value = "";
  failure.value = null;
  try {
    await props.client.openWorkspace(props.environment, props.workspace.slug);
    status.value = text.openAsked;
  } catch (error) {
    failure.value = error instanceof Error ? error.message : String(error);
  }
}
</script>

<template>
  <span class="action">
    <button
      type="button"
      :aria-label="wording?.name ?? text.openName(workspace.slug)"
      :aria-disabled="blocked !== null"
      :aria-describedby="blocked ? reasonId : undefined"
      :title="compact ? (blocked ?? undefined) : undefined"
      @click="open"
    >{{ wording?.label ?? text.open }}</button>
    <span v-if="blocked" :id="reasonId" :class="compact ? 'visually-hidden' : 'detail'">{{ blocked }}</span>
    <span role="status" class="detail">{{ status }}</span>
    <span v-if="failure" role="alert" class="reason">{{ text.actionFailed(failure) }} <ErrorHelp :error="failure" /></span>
  </span>
</template>
