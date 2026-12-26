<script setup lang="ts">
import { computed, useId } from "vue";

import type { ModelMatrix } from "../data/types";
import { modelsOf } from "../matrix";
import { configurationText, levelText } from "../strings";

// The identifiers come from the operator's file: shown as text only.
const props = defineProps<{ matrix: ModelMatrix | null | undefined; level: number; project: string }>();
const models = computed(() => (props.matrix ? modelsOf(props.matrix, props.level, props.project) : []));
const id = useId();
</script>

<template>
  <p v-if="matrix === undefined" class="detail">{{ levelText.reading }}</p>
  <p v-else-if="matrix === null" class="detail">{{ levelText.noMatrix }}</p>
  <template v-else>
    <p :id="id">{{ levelText.modelsOf(level) }}</p>
    <ol v-if="models.length" class="level-models" :aria-labelledby="id">
      <li v-for="model in models" :key="model.id">
        <span class="mono">{{ model.id }}</span>
        <span class="detail">{{ model.provider }} · {{ configurationText.access[model.access] }}</span>
        <span v-if="model.excluded" class="detail">{{ levelText.excluded }}</span>
      </li>
    </ol>
    <p v-else class="detail">{{ levelText.noModel }}</p>
    <p class="detail">{{ levelText.source }}</p>
  </template>
</template>
