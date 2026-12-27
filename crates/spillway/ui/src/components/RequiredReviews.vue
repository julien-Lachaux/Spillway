<script setup lang="ts">
// The two reviews the project requires, chosen among the jobs of its CI on GitHub. The choice is a
// pull request: nothing changes before it is merged.
import { computed, onMounted, onUnmounted, ref, shallowRef, useTemplateRef } from "vue";

import type { DataClient } from "../data/client";
import type { PullRequest, RequiredReviews } from "../data/types";
import { CommandFailure, explain, type Explained } from "../failure";
import { reviewsText as words } from "../strings";
import { webLink } from "../url";
import BaseBanner from "./BaseBanner.vue";
import BaseButton from "./BaseButton.vue";
import BaseCard from "./BaseCard.vue";
import ChooseReviews from "./ChooseReviews.vue";
import FailureNote from "./FailureNote.vue";
import StateSign from "./StateSign.vue";

const props = defineProps<{ client: DataClient; repository: string }>();

const reviews = shallowRef<RequiredReviews | null>(null);
/** `offline`: GitHub did not answer; else its account or its access is the cause. */
const failure = ref<(Explained & { offline: boolean }) | null>(null);
const reading = ref(false);
const choosing = ref(false);
const title = useTemplateRef("title");
let gone = false;
onUnmounted(() => (gone = true));

async function read(): Promise<void> {
  if (reading.value) return;
  reading.value = true;
  try {
    const answer = await props.client.requiredReviews(props.repository);
    if (gone) return;
    reviews.value = answer;
    failure.value = null;
  } catch (error) {
    failure.value = { ...explain(error), offline: !(error instanceof CommandFailure) || error.code === "failed" };
  } finally {
    reading.value = false;
  }
}
onMounted(read);

const shown = computed(() => {
  const read = reviews.value;
  if (!read) return [];
  return (["code", "security"] as const).map((kind) => {
    const name = read.current[kind];
    const job = read.jobs.find((j) => j.name === name);
    // A file that was not read may hold it.
    const gap = job ? job.reason && words.reason[job.reason] : read.unread.length ? words.unsure : words.absent;
    return { kind, name, gap };
  });
});
const pending = computed(() => reviews.value?.pending ?? null);

function choose(): void {
  if (pending.value) return;
  choosing.value = true;
  // The CI may have changed since the page was opened.
  void read();
}

function opened(request: PullRequest, asked: { code: string; security: string }): void {
  if (reviews.value) reviews.value = { ...reviews.value, pending: request, asked };
}
</script>

<template>
  <section aria-labelledby="project-reviews">
    <div class="section-head">
      <h2 id="project-reviews" ref="title" tabindex="-1">{{ words.title }}</h2>
    </div>
    <p role="status" class="detail">{{ reading && !choosing ? words.reading : "" }}</p>
    <BaseBanner v-if="pending" split severity="info">
      <div>
        <strong>{{ words.waiting(pending.number) }}</strong>
        <p>{{ words.waitingDetail(reviews?.asked ?? null) }}</p>
      </div>
      <a v-if="webLink(pending.url)" class="btn" :href="pending.url" target="_blank" rel="noreferrer">{{ words.openRequest }}</a>
    </BaseBanner>
    <BaseCard v-if="reviews" as="div" class="undeclared">
      <div>
        <dl class="pairs">
          <template v-for="{ kind, name, gap } in shown" :key="kind">
            <dt>{{ words.kind[kind] }}</dt>
            <dd>
              <span class="mono">{{ name }}</span>
              {{ " " }}<span v-if="gap" class="review-gap"><StateSign level="warning" />{{ " " }}{{ gap }}</span>
            </dd>
          </template>
        </dl>
        <p class="detail">{{ words.about }}</p>
        <p v-if="pending" id="project-reviews-why" class="detail">{{ words.blocked(pending.number) }}</p>
      </div>
      <BaseButton
        :name="words.chooseName"
        :unavailable="pending !== null"
        :aria-describedby="pending ? 'project-reviews-why' : undefined"
        @click="choose"
      >
        {{ words.choose }}
      </BaseButton>
    </BaseCard>
    <BaseBanner v-else-if="failure && !reading" split severity="warning">
      <div>
        <strong v-if="failure.offline">{{ words.unreadTitle }}</strong>
        <p>{{ words.unreadDetail }}</p>
        <FailureNote :failure="failure" />
      </div>
      <BaseButton :name="words.retryName" @click="read">{{ words.retry }}</BaseButton>
    </BaseBanner>
    <ChooseReviews
      v-if="choosing && reviews"
      :client="client"
      :repository="repository"
      :reviews="reviews"
      :reading="reading"
      :failure="failure"
      @read="read"
      @opened="opened"
      @close="choosing = false"
      @left="title?.focus()"
    />
  </section>
</template>
