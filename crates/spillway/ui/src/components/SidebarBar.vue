<script setup lang="ts">
// The small bar at the top of the sidebar: hide it, go back and forward, read the data again.
import { ref, useTemplateRef, watch } from "vue";

import { text } from "../strings";
import BaseButton from "./BaseButton.vue";

const props = defineProps<{ hidden: boolean; back: boolean; forward: boolean; refreshing: boolean }>();
defineEmits<{ toggle: []; back: []; forward: []; refresh: [] }>();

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

const pin = useTemplateRef("pin");
defineExpose({ focus: () => pin.value?.focus() });
</script>

<template>
  <!-- It carries the bar of the window over the menu: its empty room drags the window too. -->
  <div class="sidebar-bar" role="group" :aria-label="text.sidebarBar" data-tauri-drag-region="deep">
    <BaseButton
      ref="pin"
      look="picture"
      class="pin"
      aria-controls="sidebar"
      aria-keyshortcuts="Control+B"
      :name="hidden ? text.pinSidebar : text.hideSidebar"
      :title="`${hidden ? text.pinSidebar : text.hideSidebar} (Ctrl B)`"
      @click="$emit('toggle')"
    >
      <svg class="icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><rect x="3" y="4" width="18" height="16" rx="2" /><path d="M9 4v16" /></svg>
    </BaseButton>
    <BaseButton look="picture" class="history" aria-keyshortcuts="Alt+ArrowLeft" :name="text.backName" :title="`${text.backName} (Alt ←)`" :unavailable="!back" @click="$emit('back')">
      <svg class="icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path d="M19 12H5M11 6l-6 6 6 6" /></svg>
    </BaseButton>
    <BaseButton look="picture" class="history" aria-keyshortcuts="Alt+ArrowRight" :name="text.forwardName" :title="`${text.forwardName} (Alt →)`" :unavailable="!forward" @click="$emit('forward')">
      <svg class="icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path d="M5 12h14M13 6l6 6-6 6" /></svg>
    </BaseButton>
    <BaseButton look="picture" class="reread" :class="{ turning }" aria-keyshortcuts="F5" :name="text.refresh" :title="`${text.refresh} (F5)`" :unavailable="refreshing" @click="$emit('refresh')" @animationiteration="turned">
      <svg class="icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path d="M20 12a8 8 0 1 1-2.6-5.9M20 3v5h-5" /></svg>
    </BaseButton>
  </div>
</template>
