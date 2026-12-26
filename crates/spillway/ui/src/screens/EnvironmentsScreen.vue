<script setup lang="ts">
import PageHeader from "../components/PageHeader.vue";
import StatusBadge from "../components/StatusBadge.vue";
import type { EnvironmentSnapshot } from "../data/types";
import { dateTime } from "../format";
import { environmentName, hasRole } from "../model";
import { href } from "../route";
import { role, text } from "../strings";

defineProps<{ environments: EnvironmentSnapshot[] }>();

function workspaces(environment: EnvironmentSnapshot): string {
  if (!environment.workspaces) return text.unknown;
  if (!hasRole(environment, "dev")) return "—";
  const limit = environment.info?.limits.max_workspaces;
  return limit === undefined ? `${environment.workspaces.length}` : `${environment.workspaces.length} / ${limit}`;
}
</script>

<template>
  <PageHeader>
    <template #actions><a class="btn primary" :href="href('add-environment')">{{ text.addEnvironment }}</a></template>
  </PageHeader>
  <div class="scroll" role="region" tabindex="0" :aria-label="text.sections.environments">
    <table>
      <caption class="visually-hidden">{{ text.sections.environments }}</caption>
      <thead>
        <tr><th v-for="column in text.environmentColumns" :key="column" scope="col">{{ column }}</th></tr>
      </thead>
      <tbody>
        <tr v-for="environment in environments" :key="environmentName(environment)">
          <th scope="row">
            <a v-if="environment.name !== null" :href="href('environments', environment.name)">{{ environment.name }}</a>
            <template v-else>{{ environment.address }}</template>
            <span class="detail">{{ environment.name === "local" ? text.local : environment.name && environment.address }}</span>
          </th>
          <td>{{ environment.info?.roles?.map((name) => role[name]).join(", ") ?? text.unknown }}</td>
          <td>
            <StatusBadge :status="environment.status" />
            <span v-if="environment.reason" class="detail">{{ environment.reason }}</span>
          </td>
          <td class="mono">{{ environment.version ?? "—" }}</td>
          <td>{{ workspaces(environment) }}</td>
          <td>
            <time v-if="environment.last_contact" :datetime="environment.last_contact">{{ dateTime(environment.last_contact) }}</time>
            <template v-else>{{ text.never }}</template>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
