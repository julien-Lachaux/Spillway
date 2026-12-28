<script lang="ts">
/** What the key of the workstation lacks: itself, its passphrase, or its public half. */
export type KeyTask = "create" | "open" | "recover";
export const MIN_PASSPHRASE = 12;
</script>

<script setup lang="ts">
// The SSH key Git shows to GitHub: created, opened or completed here, then added to GitHub by
// hand. A passphrase is given once to the core, and leaves this form whatever the answer.
import { computed, nextTick, onMounted, onUnmounted, ref, shallowRef, useId, useTemplateRef } from "vue";

import type { DataClient } from "../data/client";
import { CommandFailure, explain, type Explained } from "../failure";
import { guidedText, ownKeyText as say } from "../strings";
import BaseBanner from "./BaseBanner.vue";
import BaseButton from "./BaseButton.vue";
import CheckBox from "./CheckBox.vue";
import CopyButton from "./CopyButton.vue";
import DialogAction from "./DialogAction.vue";
import FailureNote from "./FailureNote.vue";
import FormField from "./FormField.vue";
import GuidedPicture from "./GuidedPicture.vue";
import TextInput from "./TextInput.vue";

const props = defineProps<{
  client: DataClient;
  task: KeyTask;
  /** The key, when there is one. */
  file: string | null;
  /** The title is already that of the dialog. */
  titled?: boolean;
}>();
const emit = defineEmits<{
  /** Nothing more to do here: what needed the key can be tried again. */
  done: [];
  back: [];
}>();

const heading = useTemplateRef("heading");
const first = useTemplateRef("first");
const second = useTemplateRef("second");
const passphrase = ref("");
const repeated = ref("");
const visible = ref(false);
const without = ref(false);
const busy = ref(false);
/** Why a field is refused, tied to it. */
const refused = ref<{ field: "first" | "second"; text: string } | null>(null);
const failure = shallowRef<Explained | null>(null);
/** The public key, once it is there: only GitHub remains. */
const publicKey = ref<string | null>(null);
const opened = ref(false);
const status = ref("");

const asks = computed(() => props.task !== "create" || !without.value);

function wipe(): void {
  passphrase.value = "";
  repeated.value = "";
  visible.value = false;
}
onUnmounted(wipe);
onMounted(() => (props.titled ? first.value : heading.value)?.focus());

async function refuse(field: "first" | "second", text: string): Promise<void> {
  refused.value = { field, text };
  await nextTick();
  (field === "first" ? first : second).value?.focus();
}

async function act(given: string | undefined): Promise<void> {
  if (props.task === "open") {
    await props.client.openWorkstationKey(given!);
    emit("done");
    return;
  }
  publicKey.value =
    props.task === "create"
      ? await props.client.createWorkstationKey(given)
      : await props.client.recoverWorkstationKey(given);
  await nextTick();
  heading.value?.focus();
}

async function submit(): Promise<void> {
  if (busy.value) return;
  refused.value = null;
  failure.value = null;
  const given = asks.value ? passphrase.value : "";
  if (props.task === "create" && asks.value) {
    // Characters as the core counts them.
    if ([...given].length < MIN_PASSPHRASE) return refuse("first", say.tooShort(MIN_PASSPHRASE));
    if (given !== repeated.value) return refuse("second", say.different);
  }
  if (props.task === "open" && given === "") return refuse("first", say.missing);
  wipe();
  busy.value = true;
  try {
    await act(given === "" ? undefined : given);
  } catch (error) {
    const code = error instanceof CommandFailure ? error.code : "";
    // It appeared meanwhile: the checks say what it lacks.
    if (code === "key_exists") emit("back");
    else if (code === "key_passphrase") await refuse("first", explain(error).text);
    else failure.value = explain(error);
  } finally {
    busy.value = false;
  }
}

async function openGithub(): Promise<void> {
  failure.value = null;
  try {
    await navigator.clipboard.writeText(publicKey.value!);
    status.value = say.copied;
  } catch {
    status.value = say.notCopied;
  }
  try {
    await props.client.openGithubPage("ssh-key");
    opened.value = true;
  } catch (error) {
    failure.value = explain(error);
  }
}

const parts = (line: string) => line.split("**").map((words, index) => ({ words, strong: index % 2 === 1 }));

const id = useId();
</script>

<template>
  <form v-if="publicKey === null" :id="`${id}-form`" class="form" novalidate @submit.prevent="submit">
    <h2 v-if="!titled" ref="heading" tabindex="-1">{{ say.title[task] }}</h2>
    <p v-if="task === 'create'" class="detail">{{ say.createLead }}</p>
    <p v-else class="detail">
      {{ (task === "open" ? say.openLead : say.recoverLead)[0] }} <code>{{ file ?? ".ssh" }}</code>{{ (task === "open" ? say.openLead : say.recoverLead)[1] }}
    </p>
    <template v-if="asks">
      <FormField
        :label="task === 'create' ? say.passphrase : say.passphraseOf"
        :hint="task === 'create' ? say.hint(MIN_PASSPHRASE) : say.hintOf"
        :error="refused?.field === 'first' ? refused.text : undefined"
        v-slot="field"
      >
        <span class="with-button">
          <TextInput
            v-bind="field"
            ref="first"
            v-model="passphrase"
            :type="visible ? 'text' : 'password'"
            :autocomplete="task === 'create' ? 'new-password' : 'off'"
            autocapitalize="off"
            spellcheck="false"
            maxlength="256"
            :readonly="busy"
          />
          <BaseButton :aria-pressed="visible" @click="visible = !visible">
            {{ say.show }} <span class="visually-hidden">{{ say.showWhat }}</span>
          </BaseButton>
        </span>
      </FormField>
    </template>
    <template v-if="task === 'create'">
      <template v-if="asks">
        <FormField :label="say.repeat" :error="refused?.field === 'second' ? refused.text : undefined" v-slot="field">
          <TextInput
            v-bind="field"
            ref="second"
            v-model="repeated"
            :type="visible ? 'text' : 'password'"
            autocomplete="new-password"
            autocapitalize="off"
            spellcheck="false"
            maxlength="256"
            :readonly="busy"
          />
        </FormField>
      </template>
      <CheckBox v-model="without" :disabled="busy" @change="wipe(), (refused = null)">{{ say.without }}</CheckBox>
      <div role="status">
        <BaseBanner v-if="without" severity="warning">
          <p><strong>{{ say.withoutTitle }}</strong> {{ say.withoutDetail }}</p>
        </BaseBanner>
      </div>
      <p class="detail">{{ say.place }} <template v-if="asks">{{ say.asked }}</template></p>
    </template>
    <p v-if="failure"><FailureNote :failure="failure" /></p>
    <p role="status" class="detail">{{ busy ? say.working : "" }}</p>
    <DialogAction>
      <!-- In a dialog of its own, "Annuler" already goes back. -->
      <template v-if="!titled" #back><BaseButton :unavailable="busy" @click="busy || emit('back')">{{ say.back }}</BaseButton></template>
      <BaseButton type="submit" :form="`${id}-form`" look="primary" :unavailable="busy">{{ say.submit[task] }}</BaseButton>
    </DialogAction>
  </form>

  <div v-else class="form">
    <h2 ref="heading" tabindex="-1">{{ say.addTitle }}</h2>
    <p class="detail">{{ say.addSay }}</p>
    <p role="status"><span aria-hidden="true">✓ </span>{{ task === "create" ? say.created : say.recovered }}</p>
    <p v-for="[label, value] in [[say.name, 'Spillway'], [say.value, publicKey]] as const" :key="label" class="guided-copy">
      <span class="detail">{{ label }}</span>
      <code>{{ value }}</code>
      <CopyButton :value="value" :label="guidedText.copy(label)" />
    </p>
    <div class="key-guide">
      <ol class="guided-todo">
        <li v-for="line in say.todo" :key="line">
          <template v-for="(part, index) in parts(line)" :key="index"><strong v-if="part.strong">{{ part.words }}</strong><template v-else>{{ part.words }}</template></template>
        </li>
      </ol>
      <GuidedPicture address="github.com/settings/ssh/new" :caption="say.caption">
        <div class="f">Spillway</div>
        <div class="f">Authentication Key</div>
        <div class="hot wide">ssh-ed25519 AAAA…</div>
        <div class="hot">Add SSH key</div>
      </GuidedPicture>
    </div>
    <p v-if="failure"><FailureNote :failure="failure" /></p>
    <p role="status" class="detail">{{ status }}</p>
    <DialogAction>
      <template #back><BaseButton @click="emit('back')">{{ say.back }}</BaseButton></template>
      <!-- The main button is the same one before and after: it keeps the focus. -->
      <BaseButton v-if="opened" @click="openGithub">{{ say.openAgain }}<span aria-hidden="true"> ↗</span></BaseButton>
      <BaseButton key="main" look="primary" @click="opened ? emit('done') : openGithub()">
        <template v-if="opened">{{ say.verify }}</template>
        <template v-else>{{ say.copyAndOpen }}<span aria-hidden="true"> ↗</span></template>
      </BaseButton>
    </DialogAction>
  </div>
</template>
