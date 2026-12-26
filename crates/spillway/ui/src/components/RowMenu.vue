<script setup lang="ts">
// A disclosure rather than an ARIA menu: what it holds are ordinary buttons, reached with Tab or
// the arrows, which keep their long press, their question and the reason of a refusal.
import { onUnmounted, ref, useTemplateRef } from "vue";

defineProps<{ label: string }>();

const details = useTemplateRef("details");

/** Where the list floats: over the page, so that the frame of the table does not cut it. */
const at = ref<{ top: string; left: string }>();

function place(): void {
  const summary = details.value?.querySelector("summary");
  const items = details.value?.querySelector<HTMLElement>(".row-menu-items");
  if (!summary || !items || !details.value?.open) return;
  const from = summary.getBoundingClientRect();
  const { offsetWidth: width, offsetHeight: height } = items;
  const below = from.bottom + 4;
  const top = below + height > window.innerHeight ? Math.max(8, from.top - 4 - height) : below;
  at.value = { top: `${top}px`, left: `${Math.max(8, from.right - width)}px` };
}

/** A click elsewhere closes; not one in the question an entry asked, which gives the focus back. */
function outside(event: Event): void {
  const target = event.target;
  if (!(target instanceof Element) || details.value?.contains(target)) return;
  if (target.closest("[role='alertdialog'], .overlay")) return;
  if (details.value) details.value.open = false;
}

function listen(method: "addEventListener" | "removeEventListener"): void {
  document[method]("pointerdown", outside);
  window[method]("scroll", place, true);
  window[method]("resize", place);
}

function toggled(): void {
  listen(details.value?.open ? "addEventListener" : "removeEventListener");
  place();
}
onUnmounted(() => listen("removeEventListener"));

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
    @toggle="toggled"
    @keydown.esc="close"
    @keydown.down="move($event, 1)"
    @keydown.up="move($event, -1)"
  >
    <summary class="ghost" :aria-label="label">
      <svg class="icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false">
        <path d="M5 12h.01M12 12h.01M19 12h.01" />
      </svg>
    </summary>
    <div class="row-menu-items" :style="at"><slot /></div>
  </details>
</template>
