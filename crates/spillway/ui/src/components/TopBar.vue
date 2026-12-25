<script setup lang="ts">
// Above every screen: back inside the window, where the screen sits, and the notifications.
import { PopoverContent, PopoverPortal, PopoverRoot, PopoverTrigger } from "reka-ui";
import { computed, ref, watch } from "vue";

import type { DataClient } from "../data/client";
import type { Issue } from "../data/types";
import { href } from "../route";
import { text } from "../strings";
import IssueList from "./IssueList.vue";

/** How many notifications the bell shows. */
const SHOWN = 5;

const props = defineProps<{
  client: DataClient;
  issues: Issue[];
  /** Whether a screen of this window is behind this one. */
  back: boolean;
  /** The screen this one belongs to, when it is not a section itself. */
  parent: { label: string; href: string } | null;
  title: string;
}>();

const unread = computed(() => props.issues.filter((i) => !i.read));
const open = ref(false);
/** What was unread when the bell was opened: what is then read stays listed. */
const listed = ref<string[]>([]);
const shown = computed(() => props.issues.filter((i) => listed.value.includes(i.id)));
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
</script>

<template>
  <header class="topbar">
    <button v-if="back" type="button" class="ghost" :aria-label="text.backName" @click="goBack">
      <span aria-hidden="true">←</span> {{ text.back }}
    </button>
    <nav v-if="parent" class="crumbs" :aria-label="text.breadcrumb">
      <ol>
        <li><a :href="parent.href">{{ parent.label }}</a></li>
        <li aria-current="page">{{ title }}</li>
      </ol>
    </nav>
    <PopoverRoot v-model:open="open">
      <PopoverTrigger class="bell" :class="{ lit: unread.length }" :aria-label="text.bell(unread.length)">
        <svg class="icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false">
          <path d="M6 16v-5a6 6 0 0 1 12 0v5l2 2H4zM10 21h4" />
        </svg>
        <span v-if="unread.length" class="bell-count" aria-hidden="true">{{ unread.length }}</span>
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
          <h2>{{ text.bellTitle }}</h2>
          <p v-if="shown.length === 0" class="detail">{{ text.noUnread }}</p>
          <IssueList v-else :client="client" :issues="shown" />
          <p><a :href="href('notifications')">{{ text.allOfThem }}</a></p>
        </PopoverContent>
      </PopoverPortal>
    </PopoverRoot>
  </header>
</template>
