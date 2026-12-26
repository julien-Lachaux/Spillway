<script setup lang="ts">
import type { DataClient } from "../data/client";
import type { Repository } from "../data/types";
import { dateTime } from "../format";
import { text } from "../strings";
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
  <div class="scroll" role="region" tabindex="0" :aria-label="text.repositoriesCaption(environment)">
    <table>
      <caption class="visually-hidden">{{ text.repositoriesCaption(environment) }}</caption>
      <thead>
        <tr>
          <th v-for="column in text.repositoryColumns" :key="column" scope="col">{{ column }}</th>
          <th scope="col">{{ text.keyColumn }}</th>
        </tr>
      </thead>
      <tbody>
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
      </tbody>
    </table>
  </div>
</template>
