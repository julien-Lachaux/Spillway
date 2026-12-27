<script setup lang="ts">
import BaseButton from "../components/BaseButton.vue";
import PageHeader from "../components/PageHeader.vue";
import { computed, ref } from "vue";

import { usePerform } from "../actions";
import IssueList from "../components/IssueList.vue";
import FailureNote from "../components/FailureNote.vue";
import { explain, type Explained } from "../failure";
import type { DataClient } from "../data/client";
import type { News } from "../news";
import { href } from "../route";
import { alertsText, text } from "../strings";

const props = defineProps<{ client: DataClient; news: News[]; missing: string[] }>();

const all = ref(false);
const unread = computed(() => props.news.filter((i) => !i.read));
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
      <BaseButton v-if="unread.length" @click="markAll">{{ text.markAllRead }}</BaseButton>
      <a class="btn ghost" :href="href('configuration', 'notifications')" :aria-label="alertsText.settingsAbout">{{ alertsText.settings }}</a>
    </template>
  </PageHeader>
  <div class="tabs switches" role="group" :aria-label="text.notificationFilter">
    <BaseButton :aria-pressed="!all" @click="all = false">{{ text.unread(unread.length) }}</BaseButton>
    <BaseButton :aria-pressed="all" @click="all = true">{{ text.allNotifications(news.length) }}</BaseButton>
  </div>
  <p v-if="failure"><FailureNote :failure="failure" /></p>
  <p v-if="missing.length" class="reason">{{ text.missing(missing.join(", ")) }}</p>
  <p v-if="(all ? news : unread).length === 0" class="detail">
    {{ all ? text.noNotification : text.noUnread }}
  </p>
  <IssueList v-else :client="client" :news="all ? news : unread" />
</template>
