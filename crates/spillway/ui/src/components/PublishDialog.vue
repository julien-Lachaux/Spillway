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
import { computed, onMounted, ref, shallowRef, useTemplateRef } from "vue";

import type { PublicationRecap, WorkspaceBranch } from "../data/types";
import { explain, type Explained } from "../failure";
import { branchText, publishText as words, text } from "../strings";
import BaseBanner from "./BaseBanner.vue";
import BaseButton from "./BaseButton.vue";
import FailureNote from "./FailureNote.vue";
import FormField from "./FormField.vue";
import TextInput from "./TextInput.vue";

const props = defineProps<{
  title: string;
  /** What would be sent, read when the window opens. */
  read: () => Promise<PublicationRecap | WorkspaceBranch>;
  /** The branch of a workspace, that no task had reviewed. */
  unreviewed?: boolean;
}>();
const emit = defineEmits<{ close: []; publish: [title: string, commit: string] }>();

const titleField = useTemplateRef<{ focus(): void }>("title-field");
const title = ref(props.title);
const missing = ref(false);
const recap = shallowRef<PublicationRecap | WorkspaceBranch | null>(null);
const failure = shallowRef<Explained | null>(null);

onMounted(async () => {
  try {
    recap.value = await props.read();
  } catch (error) {
    failure.value = explain(error);
  }
});

function submit(): void {
  // Never without having shown what leaves.
  if (!recap.value) return;
  missing.value = title.value.trim() === "";
  if (missing.value) titleField.value?.focus();
  else emit("publish", title.value.trim(), recap.value.commit);
}

const branch = computed(() => (recap.value && "uncommitted" in recap.value ? recap.value : null));
const counted = ({ commits, files, added, removed }: PublicationRecap) =>
  commits === null || files === null ? null : words.contentOf(commits, files, added ?? 0, removed ?? 0);
</script>

<template>
  <DialogRoot :open="true" @update:open="(open) => open || emit('close')">
    <DialogPortal>
      <DialogOverlay class="overlay" />
      <DialogContent class="dialog">
        <DialogTitle>{{ unreviewed ? branchText.dialogTitle : words.dialogTitle }}</DialogTitle>
        <DialogDescription>{{ branch?.pushed ? branchText.leadPushed : words.dialogLead }}</DialogDescription>
        <form class="form" novalidate @submit.prevent="submit">
          <FormField :label="words.title" :error="missing ? words.titleMissing : undefined" v-slot="field">
            <TextInput
              v-bind="field"
              ref="title-field"
              v-model="title"
              maxlength="200"
              autocomplete="off"
              required
            />
          </FormField>
          <dl v-if="recap" class="recap">
            <dt>{{ words.repository }}</dt>
            <dd class="mono">{{ recap.repository }}</dd>
            <dt>{{ words.branch }}</dt>
            <dd>
              <span class="mono">{{ recap.branch }}</span> {{ words.into }} <span class="mono">{{ recap.base }}</span>
            </dd>
            <dt>{{ words.content }}</dt>
            <dd>{{ counted(recap) ?? words.contentUnknown }}</dd>
            <dt>{{ unreviewed ? branchText.commit : words.commit }}</dt>
            <dd class="mono">{{ recap.commit.slice(0, 7) }}</dd>
            <dt>{{ words.reviews }}</dt>
            <dd>{{ unreviewed ? branchText.unreviewed : words.accepted }}</dd>
          </dl>
          <p v-if="failure"><FailureNote :failure="failure" /></p>
          <p role="status" class="detail loading">{{ recap || failure ? "" : words.loading }}</p>
          <BaseBanner v-if="branch && branch.uncommitted !== 0" as="p" severity="warning">{{ branchText.uncommitted(branch.uncommitted) }}</BaseBanner>
          <BaseBanner v-if="branch && branch.workflows !== false" as="p" severity="warning">{{ branchText.workflows(branch.workflows) }}</BaseBanner>
          <template v-if="recap">
            <p class="detail">{{ words.from }}</p>
            <p v-if="recap.public !== false">
              <strong>{{ recap.public ? words.public : words.visibilityUnknown }}</strong>
            </p>
            <p v-if="!recap.release_key">{{ words.unsigned }}</p>
          </template>
          <p class="dialog-actions">
            <DialogClose as-child><BaseButton>{{ text.cancel }}</BaseButton></DialogClose>
            <BaseButton type="submit" look="primary" :unavailable="!recap">{{ unreviewed ? branchText.submit : words.submit }}</BaseButton>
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

/* Its footer has its own. */
.form p:not(.dialog-actions) {
  margin: 6px 0 0;
}

.loading:empty {
  display: none;
}
</style>
