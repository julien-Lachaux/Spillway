<script setup lang="ts">
import { computed, onMounted, ref, useId } from "vue";

import type { DataClient } from "../data/client";
import type { Configuration, Desktop, Notifications, Settings } from "../data/types";
import { alertCases, alertsText, text } from "../strings";

const props = defineProps<{
  client: DataClient;
  configuration: Configuration;
  /** For the preview of the icon's menu. */
  running: number;
  waiting: number;
  save: (change: Partial<Settings>) => Promise<void>;
}>();

const id = useId();
const chosen = computed(() => props.configuration.notifications);
/** `null`: not known yet, or it could not be asked. */
const desktop = ref<Desktop | null>(null);
onMounted(async () => {
  desktop.value = await props.client.desktop().catch(() => null);
});

const cases = Object.keys(alertCases) as (keyof typeof alertCases)[];
/** Why a switch cannot be used now. */
const noIcon = computed(() => (desktop.value?.tray === false ? alertsText.noArea : null));
const noBackground = computed(
  () => noIcon.value ?? (chosen.value.tray ? null : alertsText.iconFirst),
);

const failure = ref<string | null>(null);
const busy = ref(false);
async function toggle(key: keyof Notifications, reason: string | null = null): Promise<void> {
  if (busy.value || reason) return;
  busy.value = true;
  failure.value = null;
  try {
    await props.save({ notifications: { ...chosen.value, [key]: !chosen.value[key] } });
  } catch (error) {
    failure.value = text.actionFailed(error instanceof Error ? error.message : String(error));
  } finally {
    busy.value = false;
  }
}

const said = ref("");
async function test(): Promise<void> {
  said.value = "";
  failure.value = null;
  try {
    await props.client.testNotification();
    said.value = alertsText.tested;
  } catch (error) {
    failure.value = alertsText.testFailed(error instanceof Error ? error.message : String(error));
  }
}
</script>

<template>
  <div class="card">
    <h3 :id="`${id}-cases`">{{ alertsText.when }}</h3>
    <p class="detail">{{ alertsText.scope }}</p>
    <ul :aria-labelledby="`${id}-cases`">
      <li v-for="key in cases" :key="key">
        <span aria-hidden="true">{{ alertCases[key] }}</span>
        <button
          type="button"
          role="switch"
          class="switch"
          :aria-checked="chosen[key]"
          :aria-label="alertCases[key]"
          @click="toggle(key)"
        ></button>
      </li>
    </ul>
    <hr />
    <ul :aria-label="alertsText.area">
      <li>
        <span>
          <span aria-hidden="true">{{ alertsText.icon }}</span>
          <span v-if="noIcon" :id="`${id}-icon`" class="detail">{{ noIcon }}</span>
        </span>
        <button
          type="button"
          role="switch"
          class="switch"
          :aria-checked="chosen.tray && !noIcon"
          :aria-label="alertsText.icon"
          :aria-disabled="noIcon !== null"
          :aria-describedby="noIcon ? `${id}-icon` : undefined"
          @click="toggle('tray', noIcon)"
        ></button>
      </li>
      <li>
        <span>
          <span aria-hidden="true">{{ alertsText.background }}</span>
          <span :id="`${id}-background`" class="detail">{{ noBackground ?? alertsText.backgroundNote }}</span>
        </span>
        <button
          type="button"
          role="switch"
          class="switch"
          :aria-checked="chosen.background && !noBackground"
          :aria-label="alertsText.background"
          :aria-disabled="noBackground !== null"
          :aria-describedby="`${id}-background`"
          @click="toggle('background', noBackground)"
        ></button>
      </li>
    </ul>
    <p><button type="button" @click="test">{{ alertsText.test }}</button></p>
    <p role="status" class="detail">{{ said }}</p>
    <p v-if="failure" role="alert" class="reason">{{ failure }}</p>
  </div>
  <template v-if="chosen.tray && !noIcon">
    <h3>{{ alertsText.preview }}</h3>
    <div class="menu" role="img" :aria-label="alertsText.previewName(running, waiting)">
      <div class="can">Spillway {{ configuration.version }}</div>
      <div>{{ alertsText.state(running, waiting) }}</div>
      <hr />
      <div class="can">{{ alertsText.open }}</div>
      <div class="can">{{ desktop?.paused ? alertsText.resume : alertsText.pause }}</div>
      <hr />
      <div class="can">{{ alertsText.quit }}</div>
    </div>
  </template>
</template>

<style scoped>
.card {
  max-width: 600px;
}

h3 {
  margin: 0;
}

.card + h3 {
  margin: 16px 0 8px;
}

ul {
  margin: 0;
  padding: 0;
  list-style: none;
}

li {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 6px 0;
}

li .detail {
  display: block;
}

li .switch {
  flex: none;
}

hr {
  width: 100%;
  margin: 6px 0;
  border: 0;
  border-top: 1px solid var(--color-line);
}

.menu {
  display: inline-block;
  min-width: 230px;
  max-width: 100%;
  padding: 6px;
  border: 1px solid var(--color-line);
  border-radius: 8px;
  color: var(--color-muted);
}

.menu > div {
  padding: 5px 10px;
}

.menu > .can {
  color: var(--color-text);
}
</style>
