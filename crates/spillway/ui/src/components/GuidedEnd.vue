<script setup lang="ts">
// The last page of guided steps: what was checked, and the way out.
import { onMounted, useTemplateRef } from "vue";

import { guidedText } from "../strings";
import BaseButton from "./BaseButton.vue";
import BaseCard from "./BaseCard.vue";
import DialogAction from "./DialogAction.vue";

defineProps<{ title: string; /** Instead of « everything was checked ». */ say?: string; checked: { label: string; text: string }[] }>();
const emit = defineEmits<{ finish: [] }>();

const heading = useTemplateRef("heading");
onMounted(() => heading.value?.focus());
</script>

<template>
  <div class="guided-end">
    <h1 ref="heading" tabindex="-1">{{ title }}</h1>
    <p class="say">{{ say ?? guidedText.allChecked }}</p>
    <BaseCard as="ul">
      <li v-for="one in checked" :key="one.label">
        <span class="ok" aria-hidden="true">✓</span>
        <div>
          <strong>{{ one.label }}</strong>
          <div class="detail">{{ one.text }}</div>
        </div>
      </li>
    </BaseCard>
    <DialogAction><BaseButton large look="primary" @click="emit('finish')">{{ guidedText.finish }}</BaseButton></DialogAction>
  </div>
</template>
