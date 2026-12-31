<script setup lang="ts">
// A pull request: its number opens it, and its state is a word with a sign, never a colour alone.
import { computed } from "vue";

import type { BranchPullRequest } from "../data/types";
import { pullRequestPage } from "../github";
import { addressText, branchText } from "../strings";
import StatePill from "./StatePill.vue";

const props = defineProps<{ repository: string | null; request: BranchPullRequest }>();
const url = computed(() => props.repository && pullRequestPage(props.repository, props.request.number));
/** The look borrowed from another state: each has its own sign. */
const LOOK: Record<BranchPullRequest["state"], InstanceType<typeof StatePill>["$props"]> = {
  draft: { severity: "none" },
  open: { task: "running" },
  merged: { severity: "ok" },
  closed: { run: "cancelled" },
};
</script>

<template>
  <span class="pull-request">
    <a v-if="url" :href="url" :title="request.title" target="_blank" rel="noreferrer"
      ><span class="visually-hidden">Pull request </span>#{{ request.number }}<span aria-hidden="true">&nbsp;↗</span>{{ " " }}<span class="visually-hidden">{{ addressText.opens }}</span></a
    >
    <span v-else>#{{ request.number }}</span>
    {{ " " }}
    <StatePill v-bind="LOOK[request.state]">{{ branchText.state[request.state] }}</StatePill>
  </span>
</template>

<style scoped>
.pull-request {
  display: inline-flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 2px 8px;
}
</style>
