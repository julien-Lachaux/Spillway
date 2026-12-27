<script setup lang="ts" generic="T">
// One of a few choices, framed, with what it means. In a `fieldset` of class `choices`, which
// names the question. The attributes go to the control.
defineOptions({ inheritAttrs: false });
withDefaults(defineProps<{ type?: "radio" | "checkbox"; value?: string | number }>(), { type: "radio" });
const model = defineModel<T>();
</script>

<template>
  <label class="choice">
    <input v-bind="$attrs" v-model="model" :type="type" :value="value" />
    <span><slot /></span>
  </label>
</template>
