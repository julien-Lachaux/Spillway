<script setup lang="ts">
// The zoom of the window just changed by the wheel or the keys: said for a moment, over everything.
import { displayText } from "../strings";

defineProps<{ zoom: number; shown: boolean }>();
</script>

<template>
  <div class="zoom-note" role="status"><span v-if="shown">{{ displayText.said(zoom) }}</span></div>
</template>
