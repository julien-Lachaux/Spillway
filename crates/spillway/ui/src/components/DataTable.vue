<script setup lang="ts">
// The frame of a table: its name, its columns, and a scroll that the keyboard reaches when the
// room is short. The rows are given, each with a `<th scope="row">`.
import { computed } from "vue";

export type Column = string | { name: string; /** Only a screen reader says it. */ hidden?: true; class?: string };

const props = defineProps<{
  /** What the table is about, for a screen reader. */
  caption: string;
  columns: readonly Column[];
  /** Without its frame: in a card that is one already. */
  bare?: boolean;
}>();

const heads = computed(() => props.columns.map((one) => (typeof one === "string" ? { name: one } : one)));
</script>

<template>
  <div
    :class="bare ? 'bare-table' : 'scroll'"
    :role="bare ? undefined : 'region'"
    :tabindex="bare ? undefined : 0"
    :aria-label="bare ? undefined : caption"
  >
    <table>
      <caption class="visually-hidden">{{ caption }}</caption>
      <thead>
        <tr>
          <th v-for="column in heads" :key="column.name" scope="col" :class="column.class">
            <span v-if="column.hidden" class="visually-hidden">{{ column.name }}</span>
            <template v-else>{{ column.name }}</template>
          </th>
        </tr>
      </thead>
      <tbody>
        <slot />
      </tbody>
    </table>
  </div>
</template>
