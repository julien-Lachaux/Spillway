<script setup lang="ts">
// A setting that is on or off, and that applies at once.
const props = withDefaults(defineProps<{
  on: boolean;
  /** What is on or off: the switch has no words of its own. */
  name: string;
  /** Keeps the focus and does nothing. Say why beside it, with `aria-describedby`. */
  unavailable?: boolean;
}>(), { unavailable: undefined });
const emit = defineEmits<{ click: [] }>();
</script>

<template>
  <button
    type="button"
    role="switch"
    class="switch"
    :aria-checked="on"
    :aria-label="name"
    :aria-disabled="unavailable"
    @click="props.unavailable || emit('click')"
  ></button>
</template>
