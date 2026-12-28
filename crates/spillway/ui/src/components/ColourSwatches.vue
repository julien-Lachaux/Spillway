<script setup lang="ts">
// The choice of a main colour, each one shown in its own light. It applies at once.
import { useId } from "vue";

import type { Accent } from "../display";

defineProps<{ options: { value: Accent; label: string }[] }>();
const model = defineModel<Accent>();
const name = useId();
</script>

<template>
  <div class="swatches" role="radiogroup">
    <label v-for="{ value, label } in options" :key="value" class="colour-swatch" :data-accent="value">
      <input v-model="model" class="visually-hidden" type="radio" :name="name" :value="value" />
      <span class="dot" aria-hidden="true"></span>
      <span>{{ label }}</span>
    </label>
  </div>
</template>
