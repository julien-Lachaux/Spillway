<script setup lang="ts">
// A short message: it leaves by itself, unless the pointer or the focus is on it.
import { onMounted, onUnmounted } from "vue";

import { text } from "../strings";
import { TOAST_MS, type Toast } from "../toasts";

const props = defineProps<{ toast: Toast }>();
const emit = defineEmits<{ close: [byHand: boolean] }>();

let timer: ReturnType<typeof setTimeout> | undefined;
let hovered = false;
let focused = false;

function wait(): void {
  clearTimeout(timer);
  if (!hovered && !focused) timer = setTimeout(() => emit("close", false), TOAST_MS[props.toast.kind]);
}
function hover(value: boolean): void {
  hovered = value;
  wait();
}
function focus(value: boolean): void {
  focused = value;
  wait();
}

onMounted(wait);
onUnmounted(() => clearTimeout(timer));
</script>

<template>
  <div
    class="toast"
    :data-kind="toast.kind"
    :role="toast.kind === 'error' ? 'alert' : undefined"
    @pointerenter="hover(true)"
    @pointerleave="hover(false)"
    @focusin="focus(true)"
    @focusout="focus(false)"
  >
    <span>{{ toast.message }}</span>
    <button type="button" :aria-label="text.closeToast" @click="emit('close', true)">✕</button>
  </div>
</template>
