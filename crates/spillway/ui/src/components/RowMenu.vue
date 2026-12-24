<script setup lang="ts">
// A disclosure rather than an ARIA menu: what it holds are ordinary buttons, reached with Tab,
// which keep their long press, their question and the reason of a refusal.
import { useTemplateRef } from "vue";

defineProps<{ label: string }>();

const details = useTemplateRef("details");

function close(): void {
  if (!details.value?.open) return;
  details.value.open = false;
  details.value.querySelector("summary")?.focus();
}
</script>

<template>
  <details ref="details" class="row-menu" @keydown.esc="close">
    <summary :aria-label="label">⋯</summary>
    <div class="row-menu-items"><slot /></div>
  </details>
</template>
