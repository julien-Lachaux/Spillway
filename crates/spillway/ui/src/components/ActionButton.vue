<script setup lang="ts">
import {
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogOverlay,
  AlertDialogPortal,
  AlertDialogRoot,
  AlertDialogTitle,
  AlertDialogTrigger,
} from "reka-ui";
import { computed, onUnmounted, ref, useId } from "vue";

import { usePerform } from "../actions";
import BaseBanner from "./BaseBanner.vue";
import BaseButton from "./BaseButton.vue";
import CheckBox from "./CheckBox.vue";
import FailureNote from "./FailureNote.vue";
import FormField from "./FormField.vue";
import TextInput from "./TextInput.vue";
import { explain, type Explained } from "../failure";
import { text } from "../strings";

/** How long a deletion's button is held before it asks. */
const HOLD_MS = 600;

const props = defineProps<{
  label: string;
  done: string | (() => string);
  action: () => Promise<void>;
  /** Asked before an action that removes or stops something. */
  confirm?: {
    title: string;
    detail: string;
    /** What goes with it, under a heading. */
    list?: { heading: string; items: string[] };
    /** A name to type before the question can be answered yes. */
    typed?: { label: string; name: string };
    /** What to know before, and where to go for it first. */
    warning?: { title: string; detail: string; href: string; link: string };
    /** A box to tick before the question can be answered yes. */
    agree?: string;
    /** What the confirming button says, when the button's own words would not. */
    action?: string;
    /** Dangerous only once in the question: the button that opens it is not. */
    tone?: "danger";
  };
  /** For a deletion: a long press comes before the question. */
  hold?: boolean;
  /** The accessible name, when several buttons share a label. It contains the label. */
  name?: string;
  /** Why the action is not offered: the button stays reachable and says so. */
  blocked?: string;
  /** How it is framed. A deletion is dangerous without saying so. */
  tone?: "primary" | "danger";
}>();

const look = computed(() => props.tone ?? (props.hold ? "danger" : undefined));

const reasonId = useId();

const perform = usePerform();
const busy = ref(false);
const failure = ref<Explained | null>(null);
const open = ref(false);
const holding = ref(false);
const status = ref("");
const typed = ref("");
const agreed = ref(false);
const refused = computed(
  () =>
    (props.confirm?.typed !== undefined && typed.value !== props.confirm.typed.name) ||
    (props.confirm?.agree !== undefined && !agreed.value),
);
let timer: ReturnType<typeof setTimeout> | undefined;
function press(): void {
  if (!props.hold || busy.value || holding.value) return;
  holding.value = true;
  status.value = text.holding;
  timer = setTimeout(() => {
    holding.value = false;
    status.value = text.held;
    open.value = true;
  }, HOLD_MS);
}

function release(): void {
  if (!holding.value) return;
  clearTimeout(timer);
  holding.value = false;
  status.value = text.holdCancelled;
}

function key(event: KeyboardEvent): void {
  if (!props.hold || (event.key !== "Enter" && event.key !== " ")) return;
  event.preventDefault();
  if (!event.repeat) press();
}

function click(event: MouseEvent): void {
  if (!props.hold || busy.value) return;
  // Keys never reach here (their default is prevented): a click without a pointer comes from a
  // screen reader or a switch, which cannot hold. The question still guards the action.
  if (event.detail === 0) open.value = true;
  else if (!open.value) status.value = text.holdHint;
}

/** The trigger's own click opens nothing on a deletion: only the end of the press does. */
function toggle(wanted: boolean): void {
  open.value = wanted && !props.hold;
  if (!wanted) typed.value = "";
  if (!wanted) agreed.value = false;
  if (!wanted) status.value = "";
}

/** The key that was held is still down when the question appears. */
function repeated(event: KeyboardEvent): void {
  if (event.repeat) event.preventDefault();
}

onUnmounted(() => clearTimeout(timer));

async function run(): Promise<void> {
  if (busy.value) return;
  busy.value = true;
  failure.value = null;
  status.value = text.pending(props.label);
  try {
    await perform(props.action, props.done);
  } catch (error) {
    failure.value = explain(error);
  } finally {
    status.value = "";
    busy.value = false;
  }
}
</script>

<template>
  <span class="action">
    <template v-if="blocked">
      <BaseButton :look="look" unavailable :name="name" :aria-describedby="reasonId">{{ label }}</BaseButton>
      <span :id="reasonId" class="detail blocked">{{ blocked }}</span>
    </template>
    <AlertDialogRoot v-else-if="confirm" :open="open" @update:open="toggle">
      <AlertDialogTrigger as-child>
        <BaseButton
          :name="name"
          :unavailable="busy"
          :look="look"
          :class="{ hold, holding }"
          @pointerdown.left="press"
          @pointerup="release"
          @pointerleave="release"
          @pointercancel="release"
          @keydown="key"
          @keyup.enter.space.prevent="release"
          @blur="release"
          @click="click"
          @contextmenu="hold && $event.preventDefault()"
          >{{ label }}</BaseButton
        >
      </AlertDialogTrigger>
      <AlertDialogPortal>
        <AlertDialogOverlay class="overlay" />
        <AlertDialogContent class="dialog" @keydown.capture="repeated">
          <AlertDialogTitle>{{ confirm.title }}</AlertDialogTitle>
          <AlertDialogDescription>
            {{ confirm.detail }}
            <span v-if="confirm.warning" class="visually-hidden">{{ confirm.warning.title }}. {{ confirm.warning.detail }}</span>
          </AlertDialogDescription>
          <BaseBanner v-if="confirm.warning" severity="warning">
            <p><strong>{{ confirm.warning.title }}</strong></p>
            <p>{{ confirm.warning.detail }}</p>
            <p><a class="inline" :href="confirm.warning.href">{{ confirm.warning.link }}</a></p>
          </BaseBanner>
          <template v-if="confirm.list">
            <p><strong>{{ confirm.list.heading }}</strong></p>
            <ul class="gone">
              <li v-for="item in confirm.list.items" :key="item">{{ item }}</li>
            </ul>
          </template>
          <form v-if="confirm.typed" class="form" @submit.prevent>
            <FormField :label="confirm.typed.label" v-slot="field">
              <TextInput v-bind="field" v-model="typed" autocomplete="off" spellcheck="false" />
            </FormField>
          </form>
          <CheckBox v-if="confirm.agree" v-model="agreed">
            {{ confirm.agree }}
          </CheckBox>
          <p class="dialog-actions">
            <AlertDialogCancel as-child><BaseButton>{{ text.cancel }}</BaseButton></AlertDialogCancel>
            <!-- The action closes the question by itself: while something is missing, a button that does not. -->
            <BaseButton v-if="refused" :look="confirm.tone ?? look ?? 'primary'" unavailable>{{ confirm.action ?? label }}</BaseButton>
            <AlertDialogAction v-else as-child>
              <BaseButton :look="confirm.tone ?? look ?? 'primary'" @click="run">{{ confirm.action ?? label }}</BaseButton>
            </AlertDialogAction>
          </p>
        </AlertDialogContent>
      </AlertDialogPortal>
    </AlertDialogRoot>
    <BaseButton v-else :look="look" :name="name" :unavailable="busy" @click="run">{{ label }}</BaseButton>
    <span role="status" class="detail">{{ status }}</span>
    <FailureNote v-if="failure" :failure="failure" />
  </span>
</template>
