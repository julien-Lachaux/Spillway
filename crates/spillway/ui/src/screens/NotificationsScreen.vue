<script setup lang="ts">
import BaseButton from "../components/BaseButton.vue";
import EmptyState from "../components/EmptyState.vue";
import FilterTabs from "../components/FilterTabs.vue";
import PageHeader from "../components/PageHeader.vue";
import { computed, ref } from "vue";

import { usePerform } from "../actions";
import IssueList from "../components/IssueList.vue";
import FailureNote from "../components/FailureNote.vue";
import { explain, type Explained } from "../failure";
import type { DataClient } from "../data/client";
import type { News } from "../news";
import { href } from "../route";
import { alertsText, emptyText, text } from "../strings";

const props = defineProps<{ client: DataClient; news: News[]; missing: string[] }>();

const filter = ref<"unread" | "all">("unread");
const listed = computed(() => (filter.value === "all" ? props.news : unread.value));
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
  <FilterTabs
    v-model="filter"
    :label="text.notificationFilter"
    :options="[
      { value: 'unread', label: text.unread(unread.length) },
      { value: 'all', label: text.allNotifications(news.length) },
    ]"
  />
  <p v-if="failure"><FailureNote :failure="failure" /></p>
  <p v-if="missing.length" class="reason">{{ text.missing(missing.join(", ")) }}</p>
  <EmptyState v-if="news.length === 0" :title="emptyText.notifications.title">
    {{ emptyText.notifications.why }}
  </EmptyState>
  <p v-else-if="listed.length === 0" class="detail">{{ text.noUnread }}</p>
  <IssueList v-else :client="client" :news="listed" />
</template>
