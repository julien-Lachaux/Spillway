<script setup lang="ts">
// An address, wherever it shows: it opens in the browser, and copying it comes second. It may come
// from a repository: only a web address opens, and it is read whole before the click.
import { computed } from "vue";

import { addressText } from "../strings";
import { webLink } from "../url";
import CopyButton from "./CopyButton.vue";

const props = defineProps<{
  url: string;
  /** Without its scheme, on one line: in a table. The tooltip has it whole. */
  short?: boolean;
  /** Copied from somewhere else, or not worth copying. */
  noCopy?: boolean;
}>();
const shown = computed(() => (props.short ? props.url.replace(/^https?:\/\//, "").replace(/\/$/, "") : props.url));
</script>

<template>
  <span class="address" :class="{ short }">
    <a v-if="webLink(url)" class="mono" :href="url" :title="short ? url : undefined" target="_blank" rel="noreferrer">
      <span class="words">{{ shown }}</span><span aria-hidden="true"> ↗</span>{{ " " }}<span class="visually-hidden">{{ addressText.opens }}</span>
    </a>
    <span v-else class="mono">{{ shown }}</span>
    <CopyButton v-if="!noCopy" :value="url" />
  </span>
</template>
