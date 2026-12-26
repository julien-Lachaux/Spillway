<script setup lang="ts">
// The runs launched from one workspace, among those `run.list` gives on each runner.
import { computed, useId } from "vue";

import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot } from "../data/types";
import { dateTime } from "../format";
import { useLoad } from "../load";
import { hasRole, launchedFrom } from "../model";
import { text, workspaceRunText } from "../strings";
import RunTable from "./RunTable.vue";

const props = defineProps<{ client: DataClient; environments: EnvironmentSnapshot[]; slug: string }>();

const id = useId();
/** A text, so that reading the environments again does not ask for the runs again. */
const runners = computed(() =>
  props.environments
    .flatMap((e) => (e.name !== null && hasRole(e, "runner") ? [e.name] : []))
    .join("\n"),
);
const read = useLoad(() => {
  const slug = props.slug;
  return Promise.all(
    (runners.value ? runners.value.split("\n") : []).map((name) =>
      props.client.listRuns(name).then(
        (reading) => ({
          name,
          observed: reading.observed_at,
          runs: reading.items.filter((run) => launchedFrom(run, slug)),
        }),
        () => ({ name, observed: null, runs: null }),
      ),
    ),
  );
});
const found = computed(() => (read.value ?? []).flatMap((r) => (r.runs?.length ? [{ ...r, runs: r.runs }] : [])));
const silent = computed(() => (read.value ?? []).filter((r) => r.runs === null).map((r) => r.name));
</script>

<template>
  <section :aria-labelledby="id">
    <h2 :id="id">{{ workspaceRunText.title }}</h2>
    <p v-if="!runners" class="detail">{{ workspaceRunText.noRunner }}</p>
    <p v-else-if="!read" role="status">{{ text.loading }}</p>
    <template v-else>
      <p v-if="silent.length" class="detail">{{ workspaceRunText.unknown(silent.join(", ")) }}</p>
      <p v-else-if="!found.length" class="detail">{{ workspaceRunText.none }}</p>
      <template v-for="runner in found" :key="runner.name">
        <h3>{{ runner.name }}</h3>
        <p v-if="runner.observed" class="detail stale">{{ text.readOn(dateTime(runner.observed)) }}</p>
        <RunTable :environment="runner.name" :runs="runner.runs" />
      </template>
      <p class="detail">{{ workspaceRunText.latestOnly }}</p>
    </template>
  </section>
</template>
