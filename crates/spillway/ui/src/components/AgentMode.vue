<script setup lang="ts">
// The mode of the agents: what the default branch on GitHub declares, and the change of it, which
// is a pull request. While one waits for its review, no other can be asked for.
import {
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogOverlay,
  DialogPortal,
  DialogRoot,
  DialogTitle,
} from "reka-ui";
import { computed, onMounted, onUnmounted, ref, shallowRef, useId, useTemplateRef } from "vue";

import { usePerform } from "../actions";
import type { DataClient } from "../data/client";
import type { AgentMode, Isolation } from "../data/types";
import { CommandFailure, explain, type Explained } from "../failure";
import { href } from "../route";
import { agentModeText as words, text } from "../strings";
import BaseBanner from "./BaseBanner.vue";
import AddressLink from "./AddressLink.vue";
import BaseButton from "./BaseButton.vue";
import ChoiceCard from "./ChoiceCard.vue";
import FailureNote from "./FailureNote.vue";
import FormField from "./FormField.vue";
import LockedKey from "./LockedKey.vue";
import TextInput from "./TextInput.vue";

const props = defineProps<{
  client: DataClient;
  project: string;
  /** `owner/repo` on GitHub; `null`: the project has none. */
  repository: string | null;
  /** What a clone says, shown until GitHub is read. `null`: not known. */
  declared: Isolation | "unknown" | null;
}>();

const id = useId();
const perform = usePerform();
const button = useTemplateRef<InstanceType<typeof BaseButton>>("button");

const read = shallowRef<AgentMode | null>(null);
const unread = shallowRef<(Explained & { code: string | null }) | null>(null);
const reading = ref(false);
/** The last answer wins; none once the page is left. */
let turn = 0;

async function load(): Promise<void> {
  if (props.repository === null) return;
  const mine = ++turn;
  reading.value = true;
  try {
    const answer = await props.client.agentMode(props.repository);
    if (mine !== turn) return;
    read.value = answer;
    unread.value = null;
  } catch (error) {
    if (mine !== turn) return;
    unread.value = { ...explain(error), code: error instanceof CommandFailure ? error.code : null };
  }
  reading.value = false;
}
onMounted(load);
onUnmounted(() => turn++);

const mode = computed(() => read.value?.isolation ?? props.declared);
const pending = computed(() => read.value?.pending ?? null);
/** Why no other mode can be chosen now. */
const blocked = computed(() => {
  if (props.repository === null) return words.noGithub;
  if (unread.value) return words.unread;
  if (!read.value) return words.reading;
  return pending.value ? words.waiting : null;
});

defineExpose({ focus: () => button.value?.focus() });

const open = ref(false);
const chosen = ref<Isolation>("standard");
const image = ref("");
const busy = ref(false);
const failure = shallowRef<Explained | null>(null);

function show(): void {
  if (blocked.value || !read.value) return;
  chosen.value = read.value.isolation;
  image.value = "";
  failure.value = null;
  open.value = true;
}
/** A pull request that is being opened is waited for: its answer must not be lost. */
function toggle(wanted: boolean): void {
  if (!busy.value) open.value = wanted;
}

const asksImage = computed(() => chosen.value === "container" && read.value?.needs_image === true);
/** A first look: the core judges the reference. */
const pinned = computed(() => /^[^\s@-][^\s@]*@sha256:[0-9a-f]{64}$/.test(image.value.trim()));
/** Why nothing can be sent. */
const held = computed(() => {
  if (chosen.value === read.value?.isolation) return words.same;
  if (!asksImage.value) return null;
  if (!image.value.trim()) return words.noImage;
  return pinned.value ? null : words.badImage;
});

async function send(): Promise<void> {
  const repository = props.repository;
  if (busy.value || held.value || repository === null) return;
  busy.value = true;
  failure.value = null;
  const given = asksImage.value ? image.value.trim() : null;
  try {
    let asked = false;
    await perform(
      async () => {
        const change = await props.client.changeAgentMode(repository, chosen.value, given);
        asked = change !== null;
        // Blocked at once, without waiting for GitHub to list it.
        if (change && read.value) read.value = { ...read.value, pending: change };
      },
      () => (asked ? words.done : words.unchanged),
    );
    open.value = false;
    // The default branch changed since it was read.
    if (!asked) await load();
  } catch (error) {
    failure.value = explain(error);
    // Somebody else may have asked in the meantime: show theirs.
    if (error instanceof CommandFailure && error.code === "change_pending") await load();
  } finally {
    busy.value = false;
  }
}

const openFailure = shallowRef<Explained | null>(null);
async function openRequest(): Promise<void> {
  if (!pending.value || props.repository === null) return;
  openFailure.value = null;
  try {
    await props.client.openRepositoryPage(props.repository, { pull: pending.value.number });
  } catch (error) {
    openFailure.value = explain(error);
  }
}
</script>

<template>
  <span>{{ mode ? words.name[mode] : text.unknown }}</span>
  {{ " " }}
  <BaseButton
    ref="button"
    look="ghost"
    aria-haspopup="dialog"
    :name="words.changeName"
    :unavailable="!!blocked"
    :aria-describedby="blocked ? `${id}-blocked` : undefined"
    @click="show"
  >
    {{ words.change }}
  </BaseButton>
  <p v-if="mode" class="detail">{{ words.detail[mode] }} {{ words.where }}</p>
  <p v-if="blocked" :id="`${id}-blocked`" class="detail">{{ blocked }}</p>
  <p v-if="unread">
    <FailureNote :failure="unread" />
    {{ " " }}
    <a v-if="unread.code === 'github_not_linked'" class="inline" :href="href('link-github')">{{ words.link }}</a>
  </p>
  <BaseBanner v-if="pending" severity="info">
    <div>
      <p>
        <strong>{{ words.pending(pending.number) }}</strong>
        {{ pending.title }}<br />
        <AddressLink :url="pending.url" no-copy />
      </p>
      <p><BaseButton :name="words.openName(pending.number)" @click="openRequest">{{ words.open }}</BaseButton></p>
      <p v-if="openFailure"><FailureNote :failure="openFailure" /></p>
    </div>
  </BaseBanner>
  <p v-if="pending || unread">
    <BaseButton look="ghost" :name="words.againName" :unavailable="reading" @click="reading || load()">
      {{ words.again }}
    </BaseButton>
  </p>

  <DialogRoot :open="open" @update:open="toggle">
    <DialogPortal>
      <DialogOverlay class="overlay" />
      <DialogContent class="dialog form-dialog" @close-auto-focus.prevent="button?.focus()">
        <DialogTitle>{{ words.dialogTitle(project) }}</DialogTitle>
        <DialogDescription>{{ words.lead }}</DialogDescription>
        <form v-if="read" class="form" novalidate @submit.prevent="send">
          <fieldset class="choices">
            <legend class="visually-hidden">{{ words.title }}</legend>
            <ChoiceCard v-for="one in read.modes" :key="one" v-model="chosen" :name="`${id}-mode`" :value="one">
              <strong>{{ words.name[one] }}</strong>
              <span v-if="one === 'standard'">{{ " " + words.byDefault }}</span>
              <span v-if="one === read.isolation">{{ " " + words.current }}</span>
              <span class="detail">{{ words.detail[one] }}</span>
            </ChoiceCard>
          </fieldset>
          <p class="detail">{{ words.requirement }}</p>
          <template v-if="asksImage">
            <FormField :label="words.imageLabel" :hint="words.imageHelp" v-slot="field">
              <TextInput
                v-bind="field"
                v-model="image"
                class="mono"
                required
                spellcheck="false"
                autocomplete="off"
                :aria-invalid="!!image.trim() && !pinned"
              />
            </FormField>
          </template>
          <p v-else-if="chosen === 'container' && read.image" class="detail">
            {{ words.imageDeclared }} <code>{{ read.image }}</code>
          </p>
          <div role="status">
            <BaseBanner v-if="chosen !== 'standard' && read.has_up_command" severity="warning">
              <p>{{ words.commandsWarning }}</p>
            </BaseBanner>
          </div>
          <p v-if="held" :id="`${id}-held`" class="detail">{{ held }}</p>
          <p v-if="failure"><FailureNote :failure="failure" /></p>
          <LockedKey :client="client" :failure="failure" @opened="send" />
          <p role="status" class="detail">{{ busy ? words.sending : "" }}</p>
          <p class="dialog-actions">
            <DialogClose as-child><BaseButton :unavailable="busy">{{ text.cancel }}</BaseButton></DialogClose>
            <BaseButton type="submit" look="primary" :unavailable="!!held || busy" :aria-describedby="held ? `${id}-held` : undefined">
              {{ words.submit }}
            </BaseButton>
          </p>
        </form>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
