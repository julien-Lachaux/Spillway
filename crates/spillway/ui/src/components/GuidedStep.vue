<script lang="ts">
export interface GuidedCopy {
  /** Its name; none for a value that needs none, as a code. */
  label?: string;
  value: string;
  /** Shown large, to be read character by character. */
  code?: boolean;
}

/** `opened`: nothing can tell that it is done, the operator says so. */
export type GuidedState = "idle" | "opened" | "waiting" | "checked" | "failed";
</script>

<script setup lang="ts">
// One step: what to do, what to copy, and a single main button.
import { onMounted, useTemplateRef } from "vue";

import { guidedText } from "../strings";
import BaseButton from "./BaseButton.vue";
import CopyButton from "./CopyButton.vue";
import DialogAction from "./DialogAction.vue";
import TechnicalDetail from "./TechnicalDetail.vue";
import StateSign from "./StateSign.vue";

const props = defineProps<{
  title: string;
  /** « Étape 2 sur 4 », from the frame. */
  position?: string;
  say: string;
  copies?: GuidedCopy[];
  /** What to do there, in order. `**x**` marks the words to look for on the page. */
  todo?: string[];
  action: string;
  /** The action opens a page in the browser: it can be opened again while waiting. */
  external?: boolean;
  /** What the operator confirms once the page is open, for the state `opened`. */
  manual?: string;
  state: GuidedState;
  /** What the state is: what is waited for, what was checked, or what went wrong. */
  status?: string;
  /** The words of the core about a failure, not translated. */
  detail?: string | null;
  /** There is a step before this one. */
  previous?: boolean;
  /** After a failure of an external step: looks again without opening the page. */
  check?: string;
}>();
const emit = defineEmits<{
  /** The main button: open the page, check, or try again. */
  act: [];
  /** The step is checked, or confirmed by hand. */
  next: [];
  previous: [];
  check: [];
}>();
defineSlots<{
  /** What the step asks for, as a field. */
  default?(): unknown;
  /** Where to click, for the eye only: a `GuidedPicture`. The instructions say it in words. */
  picture?(): unknown;
  /** Where to read more about what went wrong. */
  remedy?(): unknown;
}>();

const heading = useTemplateRef("heading");
const button = useTemplateRef("button");
onMounted(() => heading.value?.focus());

const parts = (line: string) => line.split("**").map((words, index) => ({ words, strong: index % 2 === 1 }));

function main(): void {
  if (props.state === "checked" || props.state === "opened") emit("next");
  else if (props.state !== "waiting" || props.external) emit("act");
}

/** Its button goes away with the failure: the focus moves to the one that stays. */
function lookAgain(): void {
  button.value?.focus();
  emit("check");
}
</script>

<template>
  <div class="guided-step">
    <div>
      <h1 ref="heading" tabindex="-1"><span v-if="position" class="visually-hidden">{{ position }} :</span> {{ title }}</h1>
      <p class="say">{{ say }}</p>
      <template v-if="state !== 'checked'">
        <p v-for="copy in copies" :key="copy.value" class="guided-copy">
          <span v-if="copy.label" class="detail">{{ copy.label }}</span>
          <code :class="{ large: copy.code }">{{ copy.value }}</code>
          <CopyButton :value="copy.value" :label="guidedText.copy(copy.label ?? copy.value)" />
        </p>
        <slot />
        <ol v-if="todo?.length" class="guided-todo">
          <li v-for="line in todo" :key="line">
            <template v-for="(part, index) in parts(line)" :key="index"><strong v-if="part.strong">{{ part.words }}</strong><template v-else>{{ part.words }}</template></template>
          </li>
        </ol>
      </template>
      <div role="status">
        <div v-if="status" class="guided-status" :data-state="state">
          <span v-if="state === 'waiting'" class="spinner" aria-hidden="true"></span>
          <span v-else-if="state === 'checked'" class="ok" aria-hidden="true">✓</span>
          <StateSign v-else-if="state === 'failed'" level="danger" />
          <div>
            {{ status }}
            <div v-if="state === 'waiting' && external" class="detail">{{ guidedText.comeBack }}</div>
            <div v-if="detail"><TechnicalDetail :words="detail" /></div>
            <div v-if="state === 'failed' && $slots.remedy"><slot name="remedy" /></div>
          </div>
        </div>
      </div>
      <DialogAction>
        <template #back>
          <BaseButton v-if="previous" look="ghost" @click="emit('previous')">{{ guidedText.previous }}</BaseButton>
          <span v-if="position" class="detail" aria-hidden="true">{{ position }}</span>
        </template>
        <BaseButton v-if="state === 'opened' && external" large look="ghost" @click="emit('act')">{{ guidedText.again }}</BaseButton>
        <BaseButton v-if="state === 'failed' && check" large look="ghost" @click="lookAgain">{{ check }}</BaseButton>
        <!-- One button for every state: it keeps the focus when the state changes. -->
        <BaseButton
          ref="button"
          large
          :look="state !== 'waiting' ? 'primary' : undefined"
          :unavailable="state === 'waiting' && !external"
          @click="main"
        >
          <template v-if="state === 'checked'">{{ guidedText.next }}</template>
          <template v-else-if="state === 'opened'">{{ manual }}</template>
          <template v-else-if="state === 'waiting' && external">{{ guidedText.again }}</template>
          <template v-else-if="state === 'failed' && !external">{{ guidedText.retry }}</template>
          <template v-else>{{ action }}<span v-if="external" aria-hidden="true"> ↗</span></template>
        </BaseButton>
      </DialogAction>
    </div>
    <slot name="picture" />
  </div>
</template>
