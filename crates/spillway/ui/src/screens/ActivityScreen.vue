<script setup lang="ts">
import type { DataClient } from "../data/client";
import { dateTime } from "../format";
import { useLoad } from "../load";
import { href } from "../route";
import { activityType, emptyText, notificationText, text } from "../strings";
import EmptyState from "../components/EmptyState.vue";

const props = defineProps<{ client: DataClient }>();

const all = useLoad(() => props.client.activity());
</script>

<template>
  <p v-if="all === undefined" role="status">{{ text.loading }}</p>
  <p v-else-if="all === null" class="reason">{{ text.unknown }}</p>
  <template v-else>
    <p v-if="all.missing.length" class="reason">{{ text.missing(all.missing.join(", ")) }}</p>
    <EmptyState v-if="all.items.length === 0" :title="emptyText.activity.title">
      {{ emptyText.activity.why }}
    </EmptyState>
    <ul v-else class="issues">
      <li v-for="(event, index) in all.items" :key="index">
        <time :datetime="event.at">{{ dateTime(event.at) }}</time>
        <div>
          <strong>{{ activityType[event.type] }}</strong>
          <span class="detail">{{ [event.environment, event.project].filter(Boolean).join(" · ") }}</span>
        </div>
        <a
          v-if="event.task"
          :href="href('tasks', `${event.environment}/${event.task}`)"
          :aria-label="notificationText.openAbout(`${activityType[event.type]}, ${event.task}`)"
        >{{ text.open }}</a>
      </li>
    </ul>
  </template>
</template>
