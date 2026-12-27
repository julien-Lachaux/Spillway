<script setup lang="ts">
import { computed } from "vue";

import type { Worktree } from "../data/types";
import { text } from "../strings";
import StatePill from "./StatePill.vue";

const props = defineProps<{ worktree: Worktree }>();

const work = computed(() => {
  const { dirty, dirty_files, ahead } = props.worktree;
  const found: string[] = [];
  if (dirty_files === null) found.push(text.dirtyUnknown);
  else if (dirty || dirty_files > 0) found.push(text.dirtyFiles(dirty_files));
  if (ahead === null) found.push(text.noUpstream);
  else if (ahead > 0) found.push(text.ahead(ahead));
  return found;
});
</script>

<template>
  <StatePill v-if="work.length === 0" class="work" severity="ok">{{ text.clean }}</StatePill>
  <StatePill v-for="item in work" v-else :key="item" class="work" severity="warning">{{ item }}</StatePill>
</template>
