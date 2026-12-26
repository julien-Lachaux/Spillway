<script lang="ts">
export interface GuidedStepEntry {
  id: string;
  label: string;
  state: "todo" | "current" | "checked";
}
</script>

<script setup lang="ts">
// Something done by hand elsewhere, one step at a time over the whole window. It knows nothing of
// what the steps are about: the screen that uses it runs the checks.
import { DialogContent, DialogDescription, DialogPortal, DialogRoot, DialogTitle } from "reka-ui";
import { computed } from "vue";

import { guidedText } from "../strings";

const props = defineProps<{
  name: string;
  /** What the steps are for: a repository, an account. */
  subject?: string;
  steps: GuidedStepEntry[];
  /** What a step behind is, when nothing was checked: « Vérifiée » by default. */
  past?: string;
}>();
const emit = defineEmits<{ quit: [] }>();
defineSlots<{
  /** The step shown, a `GuidedStep` keyed by its id: a new one takes the focus. */
  default(props: { position: string }): unknown;
  /** A link to the documentation of the step. */
  help?(): unknown;
}>();

const position = computed(() => {
  const at = props.steps.findIndex((s) => s.state === "current");
  return at < 0 || props.steps.length < 2 ? "" : guidedText.position(at + 1, props.steps.length);
});
</script>

<template>
  <DialogRoot :open="true" @update:open="(open) => open || emit('quit')">
    <DialogPortal>
      <!-- The title of the step takes the focus, and the screen underneath takes it back. -->
      <DialogContent
        class="guided"
        @open-auto-focus.prevent
        @close-auto-focus.prevent
        @pointer-down-outside.prevent
        @interact-outside.prevent
      >
        <div class="guided-inner">
          <header class="guided-top">
            <DialogTitle as="p" class="detail">
              {{ name }}<template v-if="subject"> · <span class="mono">{{ subject }}</span></template>
            </DialogTitle>
            <DialogDescription class="visually-hidden">{{ guidedText.about }}</DialogDescription>
            <div class="actions">
              <slot name="help" />
              <button type="button" class="ghost" @click="emit('quit')">{{ guidedText.quit }}</button>
            </div>
          </header>
          <ol class="guided-rail" :aria-label="guidedText.steps">
            <li v-for="step in steps" :key="step.id" :data-state="step.state" :aria-current="step.state === 'current' ? 'step' : undefined">
              {{ step.label }}
              <small><span v-if="step.state === 'checked'" class="ok" aria-hidden="true">✓ </span>{{ step.state === "checked" && past ? past : guidedText.state[step.state] }}</small>
            </li>
          </ol>
          <div class="guided-main"><slot :position="position" /></div>
        </div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
