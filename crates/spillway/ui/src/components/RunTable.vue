<script setup lang="ts">
import type { Run } from "../data/types";
import { dateTime } from "../format";
import { runState, text } from "../strings";
import DataTable from "./DataTable.vue";
import StatePill from "./StatePill.vue";

defineProps<{ environment: string; runs: Run[] }>();
</script>

<template>
  <DataTable :caption="text.queueCaption(environment)" :columns="text.queueColumns">
    <tr v-for="run in runs" :key="run.id">
      <th scope="row">{{ run.id }}</th>
      <td>{{ run.project }}</td>
      <td>{{ run.task }}</td>
      <td>{{ run.source }}</td>
      <td>
        <StatePill :run="run.state">{{ runState[run.state] }}</StatePill>
        <span v-if="run.exit_code !== null && run.exit_code !== 0" class="detail">{{ text.exitCode(run.exit_code) }}</span>
      </td>
      <td>{{ run.started_at ? dateTime(run.started_at) : "—" }}</td>
      <td>{{ run.finished_at ? dateTime(run.finished_at) : "—" }}</td>
    </tr>
  </DataTable>
</template>
