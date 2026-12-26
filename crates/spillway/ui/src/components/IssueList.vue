<script setup lang="ts">
import { computed, ref } from "vue";

import { usePerform } from "../actions";
import type { DataClient } from "../data/client";
import type { Issue } from "../data/types";
import { describe } from "../model";
import { text } from "../strings";

const props = defineProps<{
  client: DataClient;
  issues: Issue[];
  /** In the panel of the bell: a dot for what is unread, and short rows. */
  compact?: boolean;
}>();

const shown = computed(() => props.issues.map((i) => ({ ...i, ...describe(i) })));
const perform = usePerform();
const failure = ref<string | null>(null);
async function markRead(id: string): Promise<void> {
  failure.value = null;
  try {
    await perform(() => props.client.markRead([id]), text.markedRead);
  } catch (error) {
    failure.value = error instanceof Error ? error.message : String(error);
  }
}
</script>

<template>
  <p v-if="failure" role="alert" class="reason">{{ text.actionFailed(failure) }}</p>
  <ul class="issues" :class="{ compact }">
    <li v-for="issue in shown" :key="issue.id" :data-severity="issue.severity">
      <span v-if="compact" class="unread-dot" :data-unread="!issue.read" aria-hidden="true"></span>
      <span class="badge" :data-severity="issue.severity">{{ text.severity[issue.severity] }}</span>
      <div>
        <strong>{{ issue.title }}</strong>
        <span class="detail">{{ issue.detail }}</span>
      </div>
      <a v-if="issue.href" :href="issue.href" :aria-label="text.seeAbout(issue.title)">{{ text.see }}</a>
      <!-- Kept once read, so that the focus stays on it. -->
      <button
        type="button"
        class="ghost"
        :aria-disabled="issue.read"
        :aria-label="issue.read ? text.isReadAbout(issue.title) : text.markReadAbout(issue.title)"
        @click="issue.read || markRead(issue.id)"
      >
        {{ issue.read ? text.isRead : text.markRead }}
      </button>
    </li>
  </ul>
</template>
