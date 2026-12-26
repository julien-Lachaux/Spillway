<script setup lang="ts">
import { computed } from "vue";

import type { Worktree } from "../data/types";
import { text } from "../strings";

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
  <span v-if="work.length === 0" class="badge work" data-severity="ok">{{ text.clean }}</span>
  <span v-for="item in work" v-else :key="item" class="badge work" data-severity="warning">{{ item }}</span>
</template>
