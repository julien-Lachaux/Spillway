<script setup lang="ts">
// The bar of the window, dragged by its empty room: the logotype, where the screen sits, and the notifications.
import { PopoverContent, PopoverPortal, PopoverRoot, PopoverTrigger } from "reka-ui";
import { computed, ref, watch } from "vue";

import { usePerform } from "../actions";
import logotype from "../assets/logotype-on-dark.svg";
import type { AppWindow } from "../data/window";
import BaseButton from "./BaseButton.vue";
import WindowControls from "./WindowControls.vue";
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
  frame: AppWindow;
  news: News[];
  /** The sidebar is hidden: what shows it again is here. */
  hidden: boolean;
  /** The screen this one belongs to, when it is not a section itself. */
  parent: { label: string; href: string } | null;
  /** When what is shown was read; `null`: nothing is yet. */
  readAt: string | null;
  refreshing: boolean;
  /** The last reading failed: what is shown is older. */
  missed: boolean;
  /** About the reading, for a screen reader. */
  said: string;
  /** Whether the help panel is open; `null`: the screen has none. */
  help: boolean | null;
}>();
defineEmits<{ help: []; show: [] }>();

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
  <header class="topbar" data-tauri-drag-region="deep">
    <img class="logotype" :src="logotype" alt="Spillway" />
    <BaseButton v-if="hidden" id="show-sidebar" look="ghost" class="show-sidebar" aria-controls="sidebar" aria-keyshortcuts="Control+B" @click="$emit('show')">
      {{ text.showSidebar }}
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
    <WindowControls :frame="frame" />
  </header>
</template>
