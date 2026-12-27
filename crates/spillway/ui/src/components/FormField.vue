<script setup lang="ts">
// A label above its control, then what is wrong with it and a help, both linked to the control:
// `<FormField :label="…" v-slot="field"><TextInput v-bind="field" v-model="…" /></FormField>`.
import { computed, useId } from "vue";

const props = defineProps<{
  label: string;
  /** Only a screen reader says the label: the place says it to the others, as in a table. */
  labelHidden?: boolean;
  hint?: string;
  /** What to correct. */
  error?: string;
  /** The error is checked while typing: it is said politely, after the hint, and its room is kept. */
  live?: boolean;
  /** Not said by itself: the control takes the focus, or one of several errors would cover the others. */
  quiet?: boolean;
  /** Other texts about the control, by their identifiers. */
  describedby?: string;
  /** The identifier of the control, when something else needs it. */
  id?: string;
}>();
defineSlots<{
  /** Everything the control takes: `v-bind="field"`. */
  default(field: { id: string; "aria-describedby"?: string; "aria-invalid"?: true }): unknown;
  /** More about the error, under it. */
  error?(): unknown;
}>();

const own = useId();
const control = computed(() => props.id ?? own);
const about = computed(() =>
  [(props.error || props.live) && `${control.value}-error`, props.describedby, props.hint && `${control.value}-hint`]
    .filter(Boolean)
    .join(" "),
);
const field = computed(() => ({
  id: control.value,
  "aria-describedby": about.value || undefined,
  "aria-invalid": props.error ? (true as const) : undefined,
}));
</script>

<template>
  <label :for="control" :class="{ 'visually-hidden': labelHidden }">{{ label }}</label>
  <slot v-bind="field" />
  <p v-if="error && !live" :id="`${control}-error`" :role="quiet ? undefined : 'alert'" class="reason">{{ error }}</p>
  <slot v-if="error" name="error" />
  <p v-if="hint" :id="`${control}-hint`" class="detail">{{ hint }}</p>
  <p v-if="live" :id="`${control}-error`" role="status" class="reason">{{ error }}</p>
</template>
