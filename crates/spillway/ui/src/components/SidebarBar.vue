<script setup lang="ts">
// The small bar at the top of the sidebar: go back and forward, read the data again.
import { ref, watch } from "vue";

import { text } from "../strings";
import BaseButton from "./BaseButton.vue";

const props = defineProps<{ back: boolean; forward: boolean; refreshing: boolean }>();
defineEmits<{ back: []; forward: []; refresh: [] }>();

/** A reading can be too quick to be seen: the picture always ends its turn. */
const turning = ref(false);
watch(
  () => props.refreshing,
  (now) => now && (turning.value = true),
  { flush: "sync" },
);
function turned(): void {
  if (!props.refreshing) turning.value = false;
}
</script>

<template>
  <div class="sidebar-bar" role="group" :aria-label="text.sidebarBar">
    <BaseButton look="picture" aria-keyshortcuts="Alt+ArrowLeft" :name="text.backName" :title="`${text.backName} (Alt ←)`" :unavailable="!back" @click="$emit('back')">
      <svg class="icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path d="M19 12H5M11 6l-6 6 6 6" /></svg>
    </BaseButton>
    <BaseButton look="picture" aria-keyshortcuts="Alt+ArrowRight" :name="text.forwardName" :title="`${text.forwardName} (Alt →)`" :unavailable="!forward" @click="$emit('forward')">
      <svg class="icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path d="M5 12h14M13 6l6 6-6 6" /></svg>
    </BaseButton>
    <BaseButton look="picture" class="reread" :class="{ turning }" aria-keyshortcuts="F5" :name="text.refresh" :title="`${text.refresh} (F5)`" :unavailable="refreshing" @click="$emit('refresh')" @animationiteration="turned">
      <svg class="icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path d="M20 12a8 8 0 1 1-2.6-5.9M20 3v5h-5" /></svg>
    </BaseButton>
  </div>
</template>
