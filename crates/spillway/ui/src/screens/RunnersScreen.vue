<script setup lang="ts">
import { computed } from "vue";

import StatusBadge from "../components/StatusBadge.vue";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, Run } from "../data/types";
import { dateTime } from "../format";
import { useLoad } from "../load";
import { feeders, hasRole } from "../model";
import { href } from "../route";
import { runState, text } from "../strings";

const props = defineProps<{ client: DataClient; environments: EnvironmentSnapshot[] }>();

const runners = computed(() =>
  props.environments.filter(
    (e): e is EnvironmentSnapshot & { name: string } => e.name !== null && hasRole(e, "runner"),
  ),
);
/** `null`: the runner did not answer. */
const runs = useLoad(async () => {
  const answers = runners.value.map(async (e) => {
    const list = await props.client.listRuns(e.name).catch(() => null);
    return [e.name, list] as const;
  });
  return new Map<string, Run[] | null>(await Promise.all(answers));
});

const count = (list: Run[], state: Run["state"]) => list.filter((r) => r.state === state).length;
/** The run that finished last. */
const last = (list: Run[]) =>
  list
    .filter((r) => r.finished_at !== null)
    .sort((a, b) => Date.parse(b.finished_at!) - Date.parse(a.finished_at!))[0];
</script>

<template>
  <p v-if="runners.length === 0" class="detail">{{ text.noRunner }}</p>
  <p v-else-if="runs === undefined" role="status">{{ text.loading }}</p>
  <div v-else class="scroll" role="region" tabindex="0" :aria-label="text.sections.runners">
    <table>
      <caption class="visually-hidden">{{ text.sections.runners }}</caption>
      <thead>
        <tr><th v-for="column in text.runnerColumns" :key="column" scope="col">{{ column }}</th></tr>
      </thead>
      <tbody>
        <tr v-for="runner in runners" :key="runner.name">
          <th scope="row"><a :href="href('environments', runner.name)">{{ runner.name }}</a></th>
          <td><StatusBadge :status="runner.status" /></td>
          <template v-if="runs?.get(runner.name)">
            <td>{{ count(runs.get(runner.name)!, "running") }} / {{ runner.info?.limits.max_runs ?? "?" }}</td>
            <td>{{ count(runs.get(runner.name)!, "waiting") }}</td>
          </template>
          <template v-else>
            <td>{{ text.unknown }}</td>
            <td>{{ text.unknown }}</td>
          </template>
          <td>
            <a v-for="other in feeders(environments, runner.name)" :key="other.name ?? ''" class="clone" :href="href('environments', other.name!)">{{ other.name }}</a>
            <span v-if="feeders(environments, runner.name).length === 0" class="detail">{{ text.noResult }}</span>
          </td>
          <td>
            <template v-if="runs?.get(runner.name) && last(runs.get(runner.name)!)">
              <span class="badge" :data-run="last(runs.get(runner.name)!)!.state">{{ runState[last(runs.get(runner.name)!)!.state] }}</span>
              <span class="detail">
                {{ last(runs.get(runner.name)!)!.task }} · {{ dateTime(last(runs.get(runner.name)!)!.finished_at!) }}
              </span>
            </template>
            <span v-else class="detail">{{ runs?.get(runner.name) ? text.noResult : text.unknown }}</span>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
