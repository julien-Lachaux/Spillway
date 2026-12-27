<script setup lang="ts">
// What a publication sends, before it is sent: nothing leaves this workstation until "Publier".
import {
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogOverlay,
  DialogPortal,
  DialogRoot,
  DialogTitle,
} from "reka-ui";
import { onMounted, ref, shallowRef, useId, useTemplateRef } from "vue";

import type { DataClient } from "../data/client";
import type { PublicationRecap, TrackedTask } from "../data/types";
import { explain, type Explained } from "../failure";
import { publishText as words, text } from "../strings";
import BaseButton from "./BaseButton.vue";
import FailureNote from "./FailureNote.vue";

const props = defineProps<{ client: DataClient; tracked: TrackedTask }>();
const emit = defineEmits<{ close: []; publish: [title: string, commit: string] }>();

const id = useId();
const field = useTemplateRef<HTMLInputElement>("field");
const title = ref(props.tracked.task.title);
const missing = ref(false);
const recap = shallowRef<PublicationRecap | null>(null);
const failure = shallowRef<Explained | null>(null);

onMounted(async () => {
  try {
    recap.value = await props.client.publicationRecap(props.tracked.orchestrator, props.tracked.task.id);
  } catch (error) {
    failure.value = explain(error);
  }
});

function submit(): void {
  // Never without having shown what leaves.
  if (!recap.value) return;
  missing.value = title.value.trim() === "";
  if (missing.value) field.value?.focus();
  else emit("publish", title.value.trim(), recap.value.commit);
}

const counted = ({ commits, files, added, removed }: PublicationRecap) =>
  commits === null || files === null ? null : words.contentOf(commits, files, added ?? 0, removed ?? 0);
</script>

<template>
  <DialogRoot :open="true" @update:open="(open) => open || emit('close')">
    <DialogPortal>
      <DialogOverlay class="overlay" />
      <DialogContent class="dialog">
        <DialogTitle>{{ words.dialogTitle }}</DialogTitle>
        <DialogDescription>{{ words.dialogLead }}</DialogDescription>
        <form class="form" novalidate @submit.prevent="submit">
          <label :for="id">{{ words.title }}</label>
          <input
            :id="id"
            ref="field"
            v-model="title"
            type="text"
            maxlength="200"
            autocomplete="off"
            required
            :aria-invalid="missing"
            :aria-describedby="missing ? `${id}-missing` : undefined"
          />
          <p v-if="missing" :id="`${id}-missing`" role="alert" class="reason">{{ words.titleMissing }}</p>
          <dl v-if="recap" class="recap">
            <dt>{{ words.repository }}</dt>
            <dd class="mono">{{ recap.repository }}</dd>
            <dt>{{ words.branch }}</dt>
            <dd>
              <span class="mono">{{ recap.branch }}</span> {{ words.into }} <span class="mono">{{ recap.base }}</span>
            </dd>
            <dt>{{ words.content }}</dt>
            <dd>{{ counted(recap) ?? words.contentUnknown }}</dd>
            <dt>{{ words.commit }}</dt>
            <dd class="mono">{{ recap.commit.slice(0, 7) }}</dd>
            <dt>{{ words.reviews }}</dt>
            <dd>{{ words.accepted }}</dd>
          </dl>
          <p v-if="failure"><FailureNote :failure="failure" /></p>
          <p role="status" class="detail loading">{{ recap || failure ? "" : words.loading }}</p>
          <template v-if="recap">
            <p class="detail">{{ words.from }}</p>
            <p v-if="recap.public !== false">
              <strong>{{ recap.public ? words.public : words.visibilityUnknown }}</strong>
            </p>
            <p v-if="!recap.release_key">{{ words.unsigned }}</p>
          </template>
          <p class="dialog-actions">
            <DialogClose as-child><BaseButton>{{ text.cancel }}</BaseButton></DialogClose>
            <BaseButton type="submit" look="primary" :unavailable="!recap">{{ words.submit }}</BaseButton>
          </p>
        </form>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>

<style scoped>
/* A portal: outside of `main` and of the cards, whose rules do not reach it. */
.recap {
  display: grid;
  grid-template-columns: max-content minmax(0, 1fr);
  gap: 7px 12px;
  margin: 10px 0 0;
}

.recap dt {
  color: var(--color-muted);
}

.recap dd {
  margin: 0;
  overflow-wrap: anywhere;
}

.form p {
  margin: 6px 0 0;
}

.form .dialog-actions {
  margin-top: 12px;
}

.loading:empty {
  display: none;
}
</style>
