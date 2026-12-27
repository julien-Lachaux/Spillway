<script setup lang="ts">
// Every button is this one: its look, its type and what "not available" means are written once.
import { useTemplateRef } from "vue";

const props = withDefaults(
  defineProps<
    {
      type?: "button" | "submit";
      /** The main button of a guided step. */
      large?: boolean;
      /** Keeps the focus and does nothing. Say why beside it, with `aria-describedby`. */
      unavailable?: boolean;
    } & (
      | {
          look?: "primary" | "danger" | "ghost";
          /** The accessible name, when several buttons share a label. It contains the label. */
          name?: string;
        }
      | {
          /** A picture alone: only its name says what it does. */
          look: "picture";
          name: string;
        }
    )
  >(),
  { type: "button", unavailable: undefined },
);
const emit = defineEmits<{ click: [event: MouseEvent] }>();

const button = useTemplateRef<HTMLButtonElement>("button");
defineExpose({ focus: () => button.value?.focus() });

function click(event: MouseEvent): void {
  // A form that is not ready says what is missing: its submission is its own business.
  if (!props.unavailable || props.type === "submit") emit("click", event);
}
</script>

<template>
  <button ref="button" :type="type" :class="[look, { large }]" :aria-label="name" :aria-disabled="unavailable" @click="click">
    <slot />
  </button>
</template>
