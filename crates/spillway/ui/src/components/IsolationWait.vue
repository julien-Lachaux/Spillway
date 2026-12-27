<script setup lang="ts">
// A task that waits because no environment lets its agents run without isolation.
import { computed } from "vue";

import type { DataClient } from "../data/client";
import type { TrackedTask } from "../data/types";
import { useLoad } from "../load";
import { isShared } from "../model";
import { href } from "../route";
import { trustText as words } from "../strings";
import { identityOf, isIsolated, isTrusted, type Place } from "../trust";
import BaseBanner from "./BaseBanner.vue";
import TechnicalDetail from "./TechnicalDetail.vue";
import TrustButton from "./TrustButton.vue";

const props = defineProps<{
  client: DataClient;
  tracked: TrackedTask;
  place: Place;
  /** The level the operator validates. */
  top: number;
}>();

const reachable = computed(() => props.place.environment.status === "ok");
const from = computed(() => (reachable.value ? `${props.place.environment.name}\n${props.place.repository.project}` : null));
const agents = useLoad(async () => {
  if (from.value === null) return null;
  const [environment, project] = from.value.split("\n");
  return props.client.projectAgents(environment!, project!);
});
const mode = computed(() => agents.value?.mode ?? null);
const task = computed(() => props.tracked.task);
const cause = computed(() => {
  if (isIsolated(mode.value)) return "over" as const;
  if (isTrusted(props.place.repository) !== true) return "untrusted" as const;
  return task.value.level >= props.top && isShared(props.place.environment) ? ("level" as const) : ("over" as const);
});
</script>

<template>
  <BaseBanner severity="warning">
    <p v-if="cause === 'over'">
      <strong>{{ words.wait.overTitle }}</strong> {{ words.wait.over }}
    </p>
    <template v-else>
      <p>
        <strong>{{ words.wait.title }}</strong>
        {{ words.wait.nowhere(task.project) }}
        {{
          cause === "untrusted"
            ? words.wait.untrusted(place.environment.name, identityOf(place.repository))
            : words.wait.level(place.environment.name, task.level)
        }}
        {{ words.wait.free }}
      </p>
      <p class="trust-actions">
        <TrustButton v-if="cause === 'untrusted' && reachable" :client="client" :place="place" :mode="mode" tone="primary" />
        <a class="btn" :href="href('projects', place.repository.project)" :aria-label="words.changeModeName(place.repository.project)">{{ words.changeMode }}</a>
      </p>
      <p><TechnicalDetail :words="task.log.at(-1)!.message" /></p>
    </template>
  </BaseBanner>
</template>
