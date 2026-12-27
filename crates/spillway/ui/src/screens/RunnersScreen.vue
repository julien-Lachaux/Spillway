<script setup lang="ts">
import DataTable from "../components/DataTable.vue";
import EmptyState from "../components/EmptyState.vue";
import PageHeader from "../components/PageHeader.vue";
import { computed } from "vue";

import StatePill from "../components/StatePill.vue";
import StatusBadge from "../components/StatusBadge.vue";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, Reading, Run } from "../data/types";
import { dateTime } from "../format";
import { useLoad } from "../load";
import { feeders, hasRole } from "../model";
import { href } from "../route";
import { emptyText, runState, runnerText, text } from "../strings";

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
  return new Map<string, Reading<Run> | null>(await Promise.all(answers));
});

const count = (list: Run[], state: Run["state"]) => list.filter((r) => r.state === state).length;
/** The run that finished last. */
const last = (list: Run[]) =>
  list
    .filter((r) => r.finished_at !== null)
    .sort((a, b) => Date.parse(b.finished_at!) - Date.parse(a.finished_at!))[0];
</script>

<template>
  <PageHeader :subtitle="text.runnersAbout" />
  <EmptyState v-if="runners.length === 0" :title="emptyText.runners.title">
    {{ emptyText.runners.why }}
    <template #actions>
      <a class="btn primary" :href="href('add-environment')">{{ text.addEnvironment }}</a>
    </template>
  </EmptyState>
  <p v-else-if="runs === undefined" role="status">{{ text.loading }}</p>
  <DataTable
    v-else
    :caption="text.sections.runners"
    :columns="[...text.runnerColumns, { name: text.actionsColumn, hidden: true }]"
  >
    <tr v-for="runner in runners" :key="runner.name">
      <th scope="row"><a :href="href('environments', runner.name)">{{ runner.name }}</a></th>
      <td><StatusBadge :status="runner.status" /></td>
      <template v-if="runs?.get(runner.name)">
        <td>
          {{ count(runs.get(runner.name)!.items, "running") }} / {{ runner.info?.limits.max_runs ?? "?" }}
          <span v-for="run in runs.get(runner.name)!.items.filter((r) => r.state === 'running')" :key="run.id" class="detail">
            {{ runnerText.runningRun(run.task, run.project) }}
          </span>
        </td>
        <td>{{ count(runs.get(runner.name)!.items, "waiting") }}</td>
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
        <template v-if="runs?.get(runner.name) && last(runs.get(runner.name)!.items)">
          <StatePill :run="last(runs.get(runner.name)!.items)!.state">{{ runState[last(runs.get(runner.name)!.items)!.state] }}</StatePill>
          <span class="detail">
            {{ last(runs.get(runner.name)!.items)!.task }} · {{ dateTime(last(runs.get(runner.name)!.items)!.finished_at!) }}
          </span>
        </template>
        <span v-else class="detail">{{ runs?.get(runner.name) ? text.noResult : text.unknown }}</span>
        <span v-if="runs?.get(runner.name)?.observed_at" class="detail stale">
          {{ text.readOn(dateTime(runs.get(runner.name)!.observed_at!)) }}
        </span>
      </td>
      <td>
        <a class="btn ghost" :href="href('environments', runner.name, 'queue')" :aria-label="runnerText.queueName(runner.name)">{{ runnerText.queue }}</a>
      </td>
    </tr>
  </DataTable>
  <p v-if="runners.length" class="detail">{{ runnerText.closing }}</p>
</template>
