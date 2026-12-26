<script setup lang="ts">
import { computed } from "vue";

import type { EnvironmentSnapshot, TrackedTask } from "../data/types";
import { cardUrl, taskWorkspace } from "../model";
import { text } from "../strings";
import { webLink } from "../url";

// The card, the pull request and the review workspace of a task, in the list of tasks.
const props = defineProps<{ tracked: TrackedTask; environments: EnvironmentSnapshot[] }>();

const card = computed(() => {
  const found = props.tracked.task.card;
  return found && cardUrl(found.id);
});
const review = computed(() => {
  const url = taskWorkspace(props.tracked, props.environments)?.workspace?.url;
  return url && webLink(url) ? url : null;
});
</script>

<template>
  <div>
    <a v-if="card" :href="card" target="_blank" rel="noreferrer">{{ text.trelloCard }}</a>
    <span v-else-if="tracked.task.card">{{ tracked.task.card.title }}</span>
    <span v-else class="detail">{{ text.noCard }}</span>
  </div>
  <div v-if="tracked.task.pull_request">{{ text.prNumber(tracked.task.pull_request.number) }}</div>
  <div v-if="review">
    <a :href="review" target="_blank" rel="noreferrer">{{ text.reviewUrl }}</a>
  </div>
</template>
