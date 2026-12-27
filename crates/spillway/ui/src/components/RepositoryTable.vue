<script setup lang="ts">
import type { DataClient } from "../data/client";
import type { Repository } from "../data/types";
import { dateTime } from "../format";
import { text } from "../strings";
import DataTable from "./DataTable.vue";
import KeyCheck from "./KeyCheck.vue";

defineProps<{
  client: DataClient;
  environment: string;
  repositories: Repository[];
  /** It answers now: a key can be checked. */
  reachable: boolean;
}>();
</script>

<template>
  <DataTable :caption="text.repositoriesCaption(environment)" :columns="[...text.repositoryColumns, text.keyColumn]">
    <tr v-for="repository in repositories" :key="repository.project">
      <th scope="row">{{ repository.project }}</th>
      <td><code>{{ repository.remote }}</code></td>
      <td><code>{{ repository.key.fingerprint ?? "—" }}</code></td>
      <td>{{ repository.last_fetch ? dateTime(repository.last_fetch) : text.never }}</td>
      <td>
        <KeyCheck v-if="reachable" :client="client" :environment="environment" :repository="repository" />
        <span v-else class="detail">{{ text.noActionStale }}</span>
      </td>
    </tr>
  </DataTable>
</template>
