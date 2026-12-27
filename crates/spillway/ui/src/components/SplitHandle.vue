<script setup lang="ts">
// The edge of a panel, dragged or moved with the keys to change its width: a window splitter.
defineProps<{
  /** The id of the panel it sizes. */
  controls: string;
  label: string;
  value: number;
  min: number;
  max: number;
  /** The value in words. */
  valueText: string;
}>();
defineEmits<{ drag: [event: PointerEvent]; key: [event: KeyboardEvent]; reset: [] }>();
</script>

<template>
  <!-- The default of the press is refused, or the browser starts a drag of its own and cancels this one. -->
  <div
    class="split-handle"
    role="separator"
    tabindex="0"
    aria-orientation="vertical"
    :aria-controls="controls"
    :aria-label="label"
    :aria-valuenow="value"
    :aria-valuemin="min"
    :aria-valuemax="max"
    :aria-valuetext="valueText"
    @pointerdown="$emit('drag', $event)"
    @mousedown.prevent
    @dblclick="$emit('reset')"
    @keydown="$emit('key', $event)"
  ></div>
</template>
