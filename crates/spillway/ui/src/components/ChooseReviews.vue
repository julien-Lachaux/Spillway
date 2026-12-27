<script setup lang="ts">
// Two different jobs of the CI, then a pull request that writes them in the definition.
import { DialogClose, DialogContent, DialogDescription, DialogOverlay, DialogPortal, DialogRoot, DialogTitle } from "reka-ui";
import { computed, ref, useId, watch } from "vue";

import { usePerform } from "../actions";
import type { DataClient } from "../data/client";
import type { PullRequest, RequiredReviews } from "../data/types";
import { explain, type Explained } from "../failure";
import { reviewsText as words, text } from "../strings";
import BaseBanner from "./BaseBanner.vue";
import BaseButton from "./BaseButton.vue";
import FailureNote from "./FailureNote.vue";
import FormField from "./FormField.vue";
import LockedKey from "./LockedKey.vue";
import SelectBox from "./SelectBox.vue";

type Kind = "code" | "security";
const kinds: Kind[] = ["code", "security"];

const props = defineProps<{
  client: DataClient;
  repository: string;
  reviews: RequiredReviews;
  reading: boolean;
  /** Why the last reading failed. */
  failure: (Explained & { offline: boolean }) | null;
}>();
const emit = defineEmits<{ read: []; opened: [request: PullRequest, asked: { code: string; security: string }]; close: []; left: [] }>();

const id = useId();
const perform = usePerform();
const open = ref(true);
const busy = ref(false);
const refused = ref<Explained | null>(null);
/** What was picked here; until then, what the project requires. Empty: nothing. */
const picked = ref<Partial<Record<Kind, string>>>({});

const eligible = computed(() => props.reviews.jobs.filter((job) => job.reason === null).map((job) => job.name));
/** Only a job that still can be required, whatever was read since. */
const chosen = computed(() => {
  const of = (kind: Kind) => {
    const name = picked.value[kind] ?? props.reviews.current[kind];
    return eligible.value.includes(name) ? name : "";
  };
  return { code: of("code"), security: of("security") };
});

const options = (kind: Kind) => {
  const other = chosen.value[kind === "code" ? "security" : "code"];
  return [
    { value: "", label: words.placeholder, disabled: true },
    ...props.reviews.jobs.map(({ name, files, reason }) => {
      const why = reason ? words.reason[reason] : name === other ? words.taken : null;
      return { value: name, label: words.option(name, files, why), disabled: why !== null };
    }),
  ];
};
const form = computed(() => !props.reading && !props.failure && eligible.value.length > 0);
const ready = computed(() => {
  const { code, security } = chosen.value;
  const { current } = props.reviews;
  return form.value && !busy.value && code !== "" && security !== "" && code !== security && (code !== current.code || security !== current.security);
});

async function apply(): Promise<void> {
  if (!ready.value) return;
  const { code, security } = chosen.value;
  busy.value = true;
  refused.value = null;
  let number = 0;
  try {
    await perform(async () => {
      const request = await props.client.changeReviews(props.repository, code, security);
      number = request.number;
      emit("opened", request, { code, security });
    }, () => words.opened(number));
    open.value = false;
  } catch (error) {
    refused.value = explain(error);
  } finally {
    busy.value = false;
  }
}
watch(open, (now) => now || emit("close"));

/** The button that opened it may be off now: the title of the section is always there. */
function leave(event: Event): void {
  event.preventDefault();
  emit("left");
}
</script>

<template>
  <DialogRoot v-model:open="open">
    <DialogPortal>
      <DialogOverlay class="overlay" />
      <DialogContent class="dialog" @close-auto-focus="leave">
        <DialogTitle>{{ words.dialogTitle }}</DialogTitle>
        <DialogDescription>{{ words.lead }}</DialogDescription>
        <p role="status" class="detail">{{ reading ? words.reading : "" }}</p>
        <BaseBanner v-if="failure && !reading" split severity="warning">
          <div>
            <strong v-if="failure.offline">{{ words.unreadTitle }}</strong>
            <p>{{ words.unreadDetail }}</p>
            <FailureNote :failure="failure" />
          </div>
          <BaseButton @click="emit('read')">{{ words.retry }}</BaseButton>
        </BaseBanner>
        <template v-else-if="!reading && eligible.length === 0">
          <BaseBanner split severity="info">
            <div>
              <strong>{{ words.noneTitle }}</strong>
              <p>{{ words.noneDetail }}</p>
            </div>
            <BaseButton @click="emit('read')">{{ words.readAgain }}</BaseButton>
          </BaseBanner>
          <p>{{ words.noneAdvice(reviews.defaults.code, reviews.defaults.security) }}</p>
        </template>
        <form class="form" @submit.prevent="apply">
          <template v-if="form">
            <template v-for="kind in kinds" :key="kind">
              <FormField :label="words.field[kind]" :describedby="kind === 'security' ? `${id}-hint` : undefined" v-slot="field">
                <SelectBox
                  v-bind="field"
                  :model-value="chosen[kind]"
                  :options="options(kind)"
                  @update:model-value="picked = { ...picked, [kind]: $event }"
                />
              </FormField>
            </template>
            <p :id="`${id}-hint`" class="detail">{{ words.hint }}</p>
            <p class="detail">{{ words.note }}</p>
          </template>
          <p v-if="!reading && !failure && reviews.unread.length" class="detail">{{ words.unreadFiles(reviews.unread) }}</p>
          <p v-if="refused"><FailureNote :failure="refused" /></p>
          <LockedKey :client="client" :failure="refused" @opened="apply" />
          <p class="dialog-actions">
            <DialogClose as-child><BaseButton>{{ text.cancel }}</BaseButton></DialogClose>
            <BaseButton type="submit" look="primary" :unavailable="!ready">{{ words.submit }}</BaseButton>
          </p>
        </form>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
