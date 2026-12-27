<script setup lang="ts" generic="T extends boolean | string[]">
// A choice that waits for its form, with its words. The attributes go to the box.
defineOptions({ inheritAttrs: false });
defineProps<{ value?: string | number }>();
const model = defineModel<T>();
</script>

<template>
  <label class="check"><input v-bind="$attrs" v-model="model" type="checkbox" :value="value" /> <slot /></label>
</template>
