<script setup lang="ts">
// What the project adds to an agent, beside the text of Spillway, which is never edited. The two
// are two files: emptying this one gives back the agent as it was provided.
import { DialogClose, DialogContent, DialogDescription, DialogOverlay, DialogPortal, DialogRoot, DialogTitle } from "reka-ui";
import { computed, nextTick, onMounted, ref, shallowRef, useId, useTemplateRef } from "vue";

import { usePerform } from "../actions";
import type { DataClient } from "../data/client";
import type { AgentTexts, PullRequest } from "../data/types";
import { explain, type Explained } from "../failure";
import { agentName, agentOverlayText as words, text } from "../strings";
import BaseButton from "./BaseButton.vue";
import FailureNote from "./FailureNote.vue";
import FormField from "./FormField.vue";
import LockedKey from "./LockedKey.vue";
import TextInput from "./TextInput.vue";

const props = defineProps<{ client: DataClient; repository: string; agent: string; active: boolean }>();
const emit = defineEmits<{ opened: [request: PullRequest]; close: []; left: [] }>();

const id = useId();
const perform = usePerform();
const open = ref(true);
const busy = ref(false);
const failure = ref<Explained | null>(null);
const read = shallowRef<AgentTexts | null>(null);
const own = ref("");
const input = useTemplateRef<{ focus: () => void }>("input");
onMounted(async () => {
  try {
    read.value = await props.client.agentTexts(props.repository, props.agent);
    own.value = read.value.project ?? "";
    await nextTick();
    input.value?.focus();
  } catch (error) {
    failure.value = explain(error);
  }
});

const size = computed(() => new TextEncoder().encode(own.value).length);
const tooLarge = computed(() => size.value > 32 * 1024);
const before = computed(() => read.value?.project ?? "");
const same = computed(() => own.value.trim() === before.value.trim());
const removes = computed(() => before.value !== "" && own.value.trim() === "");
const held = computed(() => !read.value || read.value.elsewhere || same.value || tooLarge.value);

function toggle(wanted: boolean): void {
  if (busy.value) return;
  open.value = wanted;
  if (!wanted) emit("close");
}
function restore(): void {
  own.value = "";
  input.value?.focus();
}
async function send(): Promise<void> {
  if (busy.value || held.value) return;
  busy.value = true;
  failure.value = null;
  let number: number | null = null;
  try {
    await perform(async () => {
      const request = await props.client.changeAgentText(props.repository, props.agent, read.value?.project ?? null, own.value.trim() || null);
      number = request?.number ?? null;
      if (request) emit("opened", request);
    }, () => (number === null ? words.unchanged : words.done(number)));
    busy.value = false;
    toggle(false);
  } catch (error) {
    failure.value = explain(error);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <DialogRoot :open="open" @update:open="toggle">
    <DialogPortal>
      <DialogOverlay class="overlay" />
      <DialogContent class="dialog form-dialog agent-dialog" @close-auto-focus.prevent="emit('left')">
        <DialogTitle>{{ words.title(agentName(agent)) }}</DialogTitle>
        <DialogDescription>{{ words.lead }}</DialogDescription>
        <p v-if="!active" class="reason">{{ words.inactive }}</p>
        <p v-if="!read && !failure" role="status">{{ text.loading }}</p>
        <form class="form" novalidate @submit.prevent="send">
          <div v-if="read" class="agent-texts">
            <div>
              <p v-if="read.elsewhere">{{ words.elsewhere }}</p>
              <FormField v-else :label="words.own" :hint="words.hint" :error="tooLarge ? words.tooLarge : ''" live v-slot="field">
                <TextInput v-bind="field" ref="input" v-model="own" multiline spellcheck="false" :placeholder="words.placeholder" />
              </FormField>
              <p class="detail mono">{{ read.project_path }}</p>
            </div>
            <div>
              <h3 :id="`${id}-given`">{{ words.given }}</h3>
              <p v-if="read.provided === null" class="reason">{{ words.notGiven }}</p>
              <pre v-else class="log" lang="en" tabindex="0" role="region" :aria-labelledby="`${id}-given`">{{ read.provided }}</pre>
              <p class="detail">{{ words.givenHelp }}</p>
              <p class="detail mono">{{ read.provided_path }}</p>
            </div>
          </div>
          <p v-if="read && !read.elsewhere" :id="`${id}-state`" role="status" :class="removes ? 'reason' : 'detail'">
            {{ removes ? words.removes : same ? words.same : words.adds }}
          </p>
          <p v-if="failure"><FailureNote :failure="failure" /></p>
          <LockedKey :client="client" :failure="failure" @opened="send" />
          <p class="dialog-actions">
            <span class="back"><BaseButton look="ghost" :unavailable="own.trim() === '' || busy" @click="restore">{{ words.restore }}</BaseButton></span>
            <DialogClose as-child><BaseButton :unavailable="busy">{{ text.cancel }}</BaseButton></DialogClose>
            <BaseButton type="submit" look="primary" :unavailable="held || busy" :aria-describedby="`${id}-state`">{{ words.submit }}</BaseButton>
          </p>
        </form>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
