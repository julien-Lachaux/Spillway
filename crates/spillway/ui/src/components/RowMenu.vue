<script setup lang="ts">
// A disclosure rather than an ARIA menu: what it holds are ordinary buttons, reached with Tab or
// the arrows, which keep their long press, their question and the reason of a refusal.
import { useTemplateRef } from "vue";

defineProps<{ label: string }>();

const details = useTemplateRef("details");

function close(): void {
  if (!details.value?.open) return;
  details.value.open = false;
  details.value.querySelector("summary")?.focus();
}

function move(event: KeyboardEvent, step: 1 | -1): void {
  if (!details.value?.open) return;
  const items = [...details.value.querySelectorAll<HTMLElement>(".row-menu-items :is(button, a[href])")];
  if (items.length === 0) return;
  event.preventDefault();
  const at = items.indexOf(document.activeElement as HTMLElement);
  const from = at === -1 && step === -1 ? 0 : at;
  items[(from + step + items.length) % items.length]!.focus();
}
</script>

<template>
  <details
    ref="details"
    class="row-menu"
    @keydown.esc="close"
    @keydown.down="move($event, 1)"
    @keydown.up="move($event, -1)"
  >
    <summary class="ghost" :aria-label="label">⋯</summary>
    <div class="row-menu-items"><slot /></div>
  </details>
</template>
