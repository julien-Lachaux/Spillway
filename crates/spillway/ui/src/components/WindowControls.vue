<script setup lang="ts">
// The buttons of the window, drawn by the application since it has no frame of the system.
import { onMounted, onUnmounted, ref } from "vue";

import type { AppWindow } from "../data/window";
import { text } from "../strings";
import BaseButton from "./BaseButton.vue";

const props = defineProps<{ frame: AppWindow }>();

const maximized = ref(false);
async function look(): Promise<void> {
  maximized.value = await props.frame.isMaximized();
}
// The system maximizes it too, by its own keys and gestures: each new size is asked about.
onMounted(() => {
  void look();
  window.addEventListener("resize", look);
});
onUnmounted(() => window.removeEventListener("resize", look));
</script>

<template>
  <!-- A dialog leaves these buttons usable: a press on them is not one "outside" of it. -->
  <div class="window-controls" role="group" :aria-label="text.windowControls" @pointerdown.stop @focusin.stop>
    <BaseButton look="picture" :name="text.minimize" :title="text.minimize" @click="frame.minimize()">
      <svg class="icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path d="M5 12h14" /></svg>
    </BaseButton>
    <BaseButton look="picture" :name="maximized ? text.restore : text.maximize" :title="maximized ? text.restore : text.maximize" @click="frame.toggleMaximize()">
      <svg class="icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false">
        <path v-if="maximized" d="M9 5h9a1 1 0 0 1 1 1v9M5 9h9a1 1 0 0 1 1 1v8a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1z" />
        <rect v-else x="5" y="5" width="14" height="14" rx="1.5" />
      </svg>
    </BaseButton>
    <BaseButton look="picture" class="window-close" :name="text.closeWindow" :title="text.closeWindow" @click="frame.close()">
      <svg class="icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path d="M6 6l12 12M18 6L6 18" /></svg>
    </BaseButton>
  </div>
</template>
