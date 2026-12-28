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
import { computed, nextTick, provide, shallowRef, useId, useTemplateRef, watch } from "vue";

import type { DataClient } from "../data/client";
import HelpPanel from "../documentation/HelpPanel.vue";
import { language, place, translate, type Place } from "../documentation/pages";
import { guidedText } from "../strings";
import BaseButton from "./BaseButton.vue";
import { dialogFooter, useReveal } from "./dialog";

const props = defineProps<{
  name: string;
  /** What the steps are for: a repository, an account. */
  subject?: string;
  steps: GuidedStepEntry[];
  /** What a step behind is, when nothing was checked: « Vérifiée » by default. */
  past?: string;
  /** The page of the documentation about the step shown, `guide/github#link-your-account`. */
  topic?: string;
  client: DataClient;
}>();
const emit = defineEmits<{ quit: [] }>();
defineSlots<{
  /** The step shown, a `GuidedStep` keyed by its id: a new one takes the focus. */
  default(props: { position: string }): unknown;
}>();

/** Where every step puts its buttons: the same place from the first one to the last. */
const footer = shallowRef<HTMLElement | null>(null);
provide(dialogFooter, footer);
const reveal = useReveal();

/** The help of the step, inside this window: the panel of the screens is under it. */
const helped = shallowRef<Place | null>(null);
const helpButton = useTemplateRef("helpButton");
const help = `guided-help-${useId()}`;

async function goTo(to: Place): Promise<void> {
  helped.value = to;
  await nextTick();
  const { part } = translate(to, language.value);
  (document.getElementById(`${help}-${part}`) ?? document.getElementById(help))?.focus();
}
async function closeHelp(): Promise<void> {
  helped.value = null;
  await nextTick();
  helpButton.value?.focus();
}
function toggleHelp(): void {
  if (helped.value) void closeHelp();
  else if (props.topic) void goTo(place(props.topic));
}
/** Escape closes the help first, then leaves the steps. */
function onEscape(event: KeyboardEvent): void {
  if (!helped.value) return;
  event.preventDefault();
  void closeHelp();
}
// It follows the step, which has the focus.
watch(
  () => props.topic,
  (topic) => {
    if (helped.value) helped.value = topic ? place(topic) : null;
  },
);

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
        @focusin="reveal"
        @open-auto-focus.prevent
        @close-auto-focus.prevent
        @pointer-down-outside.prevent
        @interact-outside.prevent
        @escape-key-down="onEscape"
      >
        <div class="guided-frame">
          <div class="guided-scroll">
            <div class="guided-inner">
              <header class="guided-top">
                <DialogTitle as="p" class="detail">
                  {{ name }}<template v-if="subject"> · <span class="mono">{{ subject }}</span></template>
                </DialogTitle>
                <DialogDescription class="visually-hidden">{{ guidedText.about }}</DialogDescription>
                <div class="actions">
                  <BaseButton v-if="topic" ref="helpButton" look="ghost" :aria-expanded="helped !== null" :aria-controls="helped ? `${help}-panel` : undefined" @click="toggleHelp">{{ guidedText.help }}</BaseButton>
                  <BaseButton look="ghost" @click="emit('quit')">{{ guidedText.quit }}</BaseButton>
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
          </div>
          <div class="step-bar"><p ref="footer"><span class="back"></span></p></div>
        </div>
        <!-- No way to the section from here: it would leave the steps. -->
        <HelpPanel v-if="helped" :id="`${help}-panel`" :prefix="help" :client="client" :place="helped" :version="null" :full="false" @go="goTo" @close="closeHelp" />
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
