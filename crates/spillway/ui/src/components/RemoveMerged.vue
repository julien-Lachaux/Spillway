<script setup lang="ts">
// Removes at once the workspaces whose pull request is merged. What is shown may be old: the core
// asks GitHub and the environment again for each one, and keeps those that still hold work.
import { computed, ref } from "vue";

import { useRemoval } from "../approvals";
import type { DataClient } from "../data/client";
import { explain } from "../failure";
import { useGithub } from "../github";
import { mergedText } from "../strings";
import ActionButton from "./ActionButton.vue";
import BaseBanner from "./BaseBanner.vue";
import type { WorkspaceRow } from "./WorkspaceTable.vue";

const props = defineProps<{ client: DataClient; rows: WorkspaceRow[] }>();

const github = useGithub();
const removal = useRemoval();
const merged = computed(() =>
  props.rows.flatMap(({ environment, stale, workspace: { slug, branch, state } }) => {
    const request = github.workspace(environment, slug)?.pull_request;
    return !stale && state !== "removing" && request?.state === "merged" ? [{ environment, slug, branch, number: request.number }] : [];
  }),
);
const confirm = computed(() => ({
  title: mergedText.title(merged.value.length),
  detail: mergedText.detail,
  list: {
    heading: mergedText.heading,
    items: merged.value.map((w) => mergedText.item(w.branch, w.environment, w.number)),
  },
  action: mergedText.confirm(merged.value.length),
  warning: merged.value.map((w) => removal(w.environment, w.slug).warning).find(Boolean),
}));

const removed = ref(0);
const kept = ref<string[]>([]);
async function remove(): Promise<void> {
  removed.value = 0;
  kept.value = [];
  // One by one: an environment does one such operation at a time.
  for (const { environment, slug, branch } of [...merged.value]) {
    try {
      await props.client.workspaceDownMerged(environment, slug);
      removed.value++;
    } catch (error) {
      kept.value.push(mergedText.why(branch, environment, explain(error).text));
    }
  }
}
</script>

<template>
  <ActionButton
    v-if="merged.length"
    :label="mergedText.remove"
    :done="() => (removed ? mergedText.removed(removed) : '')"
    :confirm="confirm"
    tone="danger"
    :action="remove"
  />
  <BaseBanner v-if="kept.length" class="kept" severity="warning" role="status">
    <p><strong>{{ mergedText.kept(kept.length) }}</strong></p>
    <ul>
      <li v-for="why in kept" :key="why">{{ why }}</li>
    </ul>
  </BaseBanner>
</template>

<style scoped>
.kept {
  flex-basis: 100%;
  margin: 4px 0;
}

.kept ul {
  margin: 4px 0 0;
  padding-left: 18px;
}
</style>
