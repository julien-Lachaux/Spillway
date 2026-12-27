<script setup lang="ts">
// Whether the repository of a project is trusted, on each environment where its agents run.
import type { DataClient } from "../data/client";
import { href } from "../route";
import { text, trustText as words } from "../strings";
import { isIsolated, isTrusted, type Mode, type Place } from "../trust";
import StatePill from "./StatePill.vue";
import TrustButton from "./TrustButton.vue";

const props = defineProps<{ client: DataClient; places: Place[]; mode: Mode }>();

function look({ repository }: Place): { state: string; severity: "ok" | "danger" | "none" } {
  const trusted = isTrusted(repository);
  if (trusted === null) return { state: words.place.unknown, severity: "none" };
  if (trusted) return { state: words.state.trusted, severity: "ok" };
  if (isIsolated(props.mode)) return { state: words.place.isolated, severity: "none" };
  return props.mode === "standard"
    ? { state: words.place.refused, severity: "danger" }
    : { state: words.state.untrusted, severity: "none" };
}
</script>

<template>
  <ul class="trust-places">
    <li v-for="place in places" :key="place.environment.name">
      <a class="inline" :href="href('environments', place.environment.name)">{{ place.environment.name }}</a>
      <StatePill :severity="look(place).severity">{{ look(place).state }}</StatePill>
      <span v-if="place.environment.status !== 'ok'" class="detail stale">{{ text.stale }}</span>
      <TrustButton v-else-if="isTrusted(place.repository) === false" :client="client" :place="place" :mode="mode" tone="ghost" />
    </li>
  </ul>
  <p class="detail">{{ words.place.about }}</p>
</template>
