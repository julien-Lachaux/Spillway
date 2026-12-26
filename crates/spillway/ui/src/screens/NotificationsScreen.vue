<script setup lang="ts">
import PageHeader from "../components/PageHeader.vue";
import { computed, ref } from "vue";

import { usePerform } from "../actions";
import IssueList from "../components/IssueList.vue";
import FailureNote from "../components/FailureNote.vue";
import { explain, type Explained } from "../failure";
import type { DataClient } from "../data/client";
import type { Issue } from "../data/types";
import { text } from "../strings";

const props = defineProps<{ client: DataClient; issues: Issue[] }>();

const all = ref(false);
const unread = computed(() => props.issues.filter((i) => !i.read));
const perform = usePerform();
const failure = ref<Explained | null>(null);
async function markAll(): Promise<void> {
  failure.value = null;
  try {
    await perform(() => props.client.markRead(unread.value.map((i) => i.id)), text.markedAllRead);
  } catch (error) {
    failure.value = explain(error);
  }
}
</script>

<template>
  <PageHeader :subtitle="text.notificationsAbout">
    <template #actions>
      <button v-if="unread.length" type="button" @click="markAll">{{ text.markAllRead }}</button>
    </template>
  </PageHeader>
  <div class="tabs switches" role="group" :aria-label="text.notificationFilter">
    <button type="button" :aria-pressed="!all" @click="all = false">{{ text.unread(unread.length) }}</button>
    <button type="button" :aria-pressed="all" @click="all = true">{{ text.allNotifications(issues.length) }}</button>
  </div>
  <p v-if="failure"><FailureNote :failure="failure" /></p>
  <p v-if="(all ? issues : unread).length === 0" class="detail">
    {{ all ? text.noNotification : text.noUnread }}
  </p>
  <IssueList v-else :client="client" :issues="all ? issues : unread" page />
</template>
