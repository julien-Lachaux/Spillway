<script setup lang="ts">
import { computed, nextTick, ref, useTemplateRef } from "vue";

import { usePerform } from "../actions";
import type { DataClient } from "../data/client";
import { dateTime, shortTime } from "../format";
import { levelGlyph } from "../model";
import type { News } from "../news";
import { href } from "../route";
import { notificationText, text } from "../strings";

const props = defineProps<{
  client: DataClient;
  news: News[];
  /** In the panel of the bell: short rows. */
  compact?: boolean;
}>();

const words = computed(() =>
  props.compact ? { ...text, open: text.see, openAbout: text.seeAbout } : notificationText,
);
const perform = usePerform();
const failure = ref<string | null>(null);
const list = useTemplateRef<HTMLElement>("list");
/** The button stays with the other action, and keeps the focus. A row that leaves the list gives it to
 * the next one; after the last, the window gives it to the title. */
async function mark(one: News, event: MouseEvent): Promise<void> {
  failure.value = null;
  const button = event.currentTarget as HTMLElement;
  const at = props.news.indexOf(one);
  try {
    await perform(
      () => props.client.markRead([one.id], !one.read),
      one.read ? text.markedUnread : text.markedRead,
    );
    await nextTick();
    if (button.isConnected) return;
    const rows = list.value?.querySelectorAll<HTMLElement>("li > button") ?? [];
    (rows[at] ?? rows[rows.length - 1])?.focus();
  } catch (error) {
    failure.value = error instanceof Error ? error.message : String(error);
  }
}
</script>

<template>
  <p v-if="failure" role="alert" class="reason">{{ text.actionFailed(failure) }}</p>
  <ul ref="list" class="issues" :class="compact ? 'compact' : 'page'">
    <li v-for="one in news" :key="one.id">
      <span class="unread-dot" :data-unread="!one.read" aria-hidden="true"></span>
      <time v-if="!compact" :datetime="one.at" :title="dateTime(one.at)">{{ shortTime(one.at) }}</time>
      <span class="glyph" :data-level="one.level" aria-hidden="true">{{ levelGlyph[one.level] }}</span>
      <div>
        <span v-if="!one.read" class="visually-hidden">{{ notificationText.unread }}</span>
        <span class="visually-hidden">{{ text.journalLevels[one.level] }} : </span>
        <strong>{{ one.title }}</strong>
        <span class="detail">
          {{ (compact ? [one.detail] : [one.kind, one.detail]).filter(Boolean).join(" · ") }}<template v-if="one.open && !compact"> · <a class="inline" :href="href('overview')">{{ notificationText.stillOpen }}</a></template>
        </span>
      </div>
      <a v-if="one.href" :href="one.href" :aria-label="words.openAbout(one.title)">{{ words.open }}</a>
      <button
        type="button"
        class="ghost"
        :aria-label="one.read ? words.markUnreadAbout(one.title) : words.markReadAbout(one.title)"
        @click="mark(one, $event)"
      >
        {{ one.read ? words.markUnread : words.markRead }}
      </button>
    </li>
  </ul>
</template>
