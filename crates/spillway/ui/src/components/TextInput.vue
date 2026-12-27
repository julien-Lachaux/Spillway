<script setup lang="ts" generic="T extends string | number | undefined">
// What is typed: a line, or several with `multiline`. In a FormField, or with an `aria-label`.
import { useTemplateRef } from "vue";

withDefaults(defineProps<{ type?: "text" | "email" | "password" | "number"; multiline?: boolean }>(), { type: "text" });
const [model, modifiers] = defineModel<T, "trim">({ required: true });

const input = useTemplateRef<HTMLInputElement | HTMLTextAreaElement>("input");
defineExpose({ focus: () => input.value?.focus(), select: () => input.value?.select() });
</script>

<template>
  <textarea v-if="multiline" ref="input" v-model="model"></textarea>
  <!-- Trimmed here too: the field would lose the space that is being typed. -->
  <input v-else-if="modifiers.trim" ref="input" v-model.trim="model" :type="type" />
  <input v-else ref="input" v-model="model" :type="type" />
</template>
