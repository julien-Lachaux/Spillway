<script setup lang="ts" generic="T extends string">
// Several views of one subject, one shown at a time. Each view is the slot named as its tab.
import { TabsContent, TabsList, TabsRoot, TabsTrigger } from "reka-ui";

export interface Tab<T extends string> {
  value: T;
  label: string;
  /** How many the view holds. A text is read with the label; a number is only drawn, when the view says it. */
  count?: number | string;
}

defineProps<{ /** What the views are about. */ label: string; tabs: readonly Tab<T>[] }>();
defineSlots<Partial<Record<T, () => unknown>>>();
const shown = defineModel<T>({ required: true });
</script>

<template>
  <TabsRoot :model-value="shown" activation-mode="automatic" @update:model-value="shown = $event as T">
    <TabsList class="tabs" :aria-label="label">
      <TabsTrigger v-for="tab in tabs" :key="tab.value" :value="tab.value">
        {{ typeof tab.count === "string" ? `${tab.label} ` : tab.label }}<span
          v-if="tab.count !== undefined"
          class="tab-count"
          :aria-hidden="typeof tab.count === 'number' || undefined"
          >{{ tab.count }}</span>
      </TabsTrigger>
    </TabsList>
    <TabsContent v-for="tab in tabs" :key="tab.value" :value="tab.value">
      <slot :name="tab.value" />
    </TabsContent>
  </TabsRoot>
</template>
