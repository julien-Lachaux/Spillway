<script setup lang="ts">
import { computed, ref } from "vue";

import { usePerform } from "../actions";
import FailureNote from "./FailureNote.vue";
import { explain, type Explained } from "../failure";
import type { DataClient } from "../data/client";
import type { Issue } from "../data/types";
import { describe } from "../model";
import { notificationText, text } from "../strings";

const props = defineProps<{
  client: DataClient;
  issues: Issue[];
  /** In the panel of the bell: a dot for what is unread, and short rows. */
  compact?: boolean;
  /** On the screen of the notifications: a dot for what is unread, and its own words. */
  page?: boolean;
}>();

const shown = computed(() => props.issues.map((i) => ({ ...i, ...describe(i) })));
const words = computed(() => (props.page ? notificationText : { ...text, open: text.see, openAbout: text.seeAbout }));
const perform = usePerform();
const failure = ref<Explained | null>(null);
async function markRead(id: string): Promise<void> {
  failure.value = null;
  try {
    await perform(() => props.client.markRead([id]), text.markedRead);
  } catch (error) {
    failure.value = explain(error);
  }
}
</script>

<template>
  <p v-if="failure"><FailureNote :failure="failure" /></p>
  <ul class="issues" :class="{ compact, page }">
    <li v-for="issue in shown" :key="issue.id" :data-severity="issue.severity">
      <span v-if="compact || page" class="unread-dot" :data-unread="!issue.read" aria-hidden="true"></span>
      <span class="badge" :data-severity="issue.severity">{{ text.severity[issue.severity] }}</span>
      <div>
        <span v-if="page && !issue.read" class="visually-hidden">{{ notificationText.unread }}</span>
        <strong>{{ issue.title }}</strong>
        <span class="detail">{{ issue.detail }}</span>
      </div>
      <a v-if="issue.href" :href="issue.href" :aria-label="words.openAbout(issue.title)">{{ words.open }}</a>
      <!-- Kept once read, so that the focus stays on it. -->
      <button
        type="button"
        class="ghost"
        :aria-disabled="issue.read"
        :aria-label="issue.read ? text.isReadAbout(issue.title) : words.markReadAbout(issue.title)"
        @click="issue.read || markRead(issue.id)"
      >
        {{ issue.read ? text.isRead : words.markRead }}
      </button>
    </li>
  </ul>
</template>
