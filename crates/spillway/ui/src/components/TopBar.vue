<script setup lang="ts">
// Above every screen: back inside the window, where the screen sits, and the notifications.
import { PopoverContent, PopoverPortal, PopoverRoot, PopoverTrigger } from "reka-ui";
import { computed, ref, watch } from "vue";

import { usePerform } from "../actions";
import BaseButton from "./BaseButton.vue";
import FailureNote from "./FailureNote.vue";
import { explain, type Explained } from "../failure";
import type { DataClient } from "../data/client";
import { shortTime } from "../format";
import type { News } from "../news";
import { href } from "../route";
import { text } from "../strings";
import IssueList from "./IssueList.vue";
import SectionIcon from "./SectionIcon.vue";

/** How many notifications the bell shows. */
const SHOWN = 5;

const props = defineProps<{
  client: DataClient;
  news: News[];
  /** Whether a screen of this window is behind this one. */
  back: boolean;
  /** The screen this one belongs to, when it is not a section itself. */
  parent: { label: string; href: string } | null;
  /** When what is shown was read; `null`: nothing is yet. */
  readAt: string | null;
  refreshing: boolean;
  /** The last reading failed: what is shown is older. */
  missed: boolean;
  /** About the reading, for a screen reader. */
  said: string;
  /** Whether the sidebar keeps only its icons. */
  folded: boolean;
  /** Whether the help panel is open; `null`: the screen has none. */
  help: boolean | null;
}>();
defineEmits<{ refresh: []; fold: []; help: [] }>();

const unread = computed(() => props.news.filter((i) => !i.read));
const open = ref(false);
/** What was unread when the bell was opened: what is then read stays listed. */
const listed = ref<string[]>([]);
const shown = computed(() => props.news.filter((i) => listed.value.includes(i.id)));
/** Set when a link of the bell navigates: the new screen then takes the focus. */
let going = false;

watch(open, (value) => {
  if (!value) return;
  going = false;
  listed.value = unread.value.slice(0, SHOWN).map((i) => i.id);
});

function follow(event: MouseEvent): void {
  if (!(event.target instanceof Element) || !event.target.closest("a[href]")) return;
  going = true;
  open.value = false;
}

function closed(event: Event): void {
  if (going) event.preventDefault();
}

const goBack = () => history.back();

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
  <header class="topbar">
    <BaseButton
      look="picture"
      class="sidebar-toggle"
      aria-controls="sidebar"
      :aria-expanded="!folded"
      :name="folded ? text.unfoldSidebar : text.foldSidebar"
      :title="folded ? text.unfoldSidebar : text.foldSidebar"
      @click="$emit('fold')"
    >
      <svg class="icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false">
        <rect x="3" y="4" width="18" height="16" rx="2" /><path d="M9 4v16" />
      </svg>
    </BaseButton>
    <BaseButton v-if="back" look="ghost" :name="text.backName" @click="goBack">
      <span aria-hidden="true">←</span> {{ text.back }}
    </BaseButton>
    <nav v-if="parent" class="crumbs" :aria-label="text.breadcrumb">
      <ol>
        <li><a :href="parent.href">{{ parent.label }}</a></li>
      </ol>
    </nav>
    <div class="refresh">
      <span v-if="readAt" :class="missed ? 'reason' : 'detail'">
        {{ missed ? text.readMissed : text.readAt }} <time :datetime="readAt">{{ shortTime(readAt) }}</time>
      </span>
      <BaseButton look="ghost" :unavailable="refreshing" @click="$emit('refresh')">{{ text.refresh }}</BaseButton>
      <span role="status" class="visually-hidden">{{ said }}</span>
    </div>
    <BaseButton
      v-if="help !== null"
      id="help-button"
      look="ghost"
      class="help-button"
      :name="text.helpName"
      :aria-expanded="help"
      :aria-controls="help ? 'help-panel' : undefined"
      @click="$emit('help')"
    >
      <SectionIcon screen="docs" />{{ text.help }}
    </BaseButton>
    <PopoverRoot v-model:open="open">
      <PopoverTrigger as-child>
        <BaseButton look="picture" class="bell" :class="{ lit: unread.length }" :name="text.bell(unread.length)">
          <svg class="icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false">
            <path d="M6 16v-5a6 6 0 0 1 12 0v5l2 2H4zM10 21h4" />
          </svg>
          <span v-if="unread.length" class="bell-count" aria-hidden="true">{{ unread.length }}</span>
        </BaseButton>
      </PopoverTrigger>
      <PopoverPortal>
        <!-- Named by the bell. -->
        <PopoverContent
          class="popover"
          align="end"
          :collision-padding="8"
          @click="follow"
          @close-auto-focus="closed"
        >
          <div class="popover-head">
            <h2>{{ text.bellTitle }}</h2>
            <span class="detail">{{ text.bellUnread(unread.length) }}</span>
            <BaseButton v-if="unread.length" look="ghost" @click="markAll">{{ text.markAllRead }}</BaseButton>
          </div>
          <p v-if="failure"><FailureNote :failure="failure" /></p>
          <p v-if="shown.length === 0" class="detail">{{ text.noUnread }}</p>
          <IssueList v-else :client="client" :news="shown" compact />
          <p class="popover-foot"><a :href="href('notifications')">{{ text.allOfThem }}</a></p>
        </PopoverContent>
      </PopoverPortal>
    </PopoverRoot>
  </header>
</template>
