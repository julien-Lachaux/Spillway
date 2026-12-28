<script setup lang="ts">
// The name of a branch: it opens its page on GitHub, once GitHub has it.
import { computed } from "vue";

import { branchPage } from "../github";
import { addressText, branchText } from "../strings";

const props = defineProps<{
  branch: string;
  /** `owner/name`; `null`: not on GitHub, the name is then a text. */
  repository: string | null;
  /** GitHub has the branch; `null`: not known. */
  there: boolean | null;
  /** Its pull request is merged, and GitHub has the branch no more. */
  gone?: boolean;
  /** Beside a name that opens something else: the link says "GitHub". */
  beside?: boolean;
}>();
const url = computed(() =>
  props.repository && props.there !== false ? branchPage(props.repository, props.branch) : null,
);
</script>

<template>
  <span class="branch">
    <a
      v-if="url"
      :class="{ mono: !beside }"
      :href="url"
      :title="url"
      target="_blank"
      rel="noreferrer"
      ><span v-if="beside" class="visually-hidden">{{ branch }} : </span>{{ beside ? "GitHub" : branch }}<span aria-hidden="true">&nbsp;↗</span>{{ " " }}<span class="visually-hidden">{{ addressText.opens }}</span></a
    >
    <template v-else-if="!beside">
      <span class="mono">{{ branch }}</span>
      <template v-if="repository">{{ " " }}<span class="detail">{{ gone ? branchText.gone : branchText.notThere }}</span></template>
    </template>
  </span>
</template>

<style scoped>
.branch {
  overflow-wrap: anywhere;
}

.detail {
  display: inline;
}
</style>
