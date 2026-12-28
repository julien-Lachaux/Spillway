<script setup lang="ts">
// The zoom of the window just changed by the wheel or the keys: said for a moment, over everything.
import { displayText } from "../strings";

defineProps<{ zoom: number; shown: boolean }>();
</script>

<template>
  <!-- `aria-live` is written too: a dialog hides all the rest of the page but what bears it. -->
  <div class="zoom-note" role="status" aria-live="polite"><span v-if="shown">{{ displayText.said(zoom) }}</span></div>
</template>
