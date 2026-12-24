<script setup lang="ts">
import ActionButton from "../components/ActionButton.vue";
import CopyButton from "../components/CopyButton.vue";
import OpenButton from "../components/OpenButton.vue";
import RestartButton from "../components/RestartButton.vue";
import RouteProbe from "../components/RouteProbe.vue";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, Workspace } from "../data/types";
import { computed } from "vue";
import { dateTime } from "../format";
import { useLoad } from "../load";
import { href } from "../route";
import { text, workspaceState } from "../strings";
import { webLink } from "../url";

const props = defineProps<{
  client: DataClient;
  environment: EnvironmentSnapshot & { name: string };
  workspace: Workspace;
}>();

const containers = useLoad(() => props.client.containers(props.environment.name, props.workspace.slug));
const host = computed(() => {
  const url = props.workspace.url;
  return url && webLink(url) && URL.canParse(url) ? new URL(url).hostname : null;
});
const logs = useLoad(() => props.client.logs(props.environment.name, props.workspace.slug));
</script>

<template>
  <p><a :href="href('workspaces')">{{ text.allWorkspaces }}</a></p>
  <p v-if="environment.status !== 'ok'" class="reason">{{ environment.reason }}</p>
  <p v-if="workspace.error" class="reason">{{ workspace.error.message }}</p>
  <p v-if="environment.status === 'ok'" class="actions">
    <OpenButton :client="client" :environment="environment.name" :workspace="workspace" />
    <RestartButton :client="client" :environment="environment.name" :workspace="workspace" />
    <ActionButton
      :label="text.removeWorkspace"
      :done="text.removed(workspace.slug)"
      :confirm="{ title: text.removeTitle(workspace.slug), detail: text.removeDetail }"
      hold
      :action="() => client.workspaceDown(environment.name, workspace.slug)"
    />
  </p>

  <div class="card">
    <h2>{{ text.information }}</h2>
    <dl>
      <dt>{{ text.project }}</dt>
      <dd><a :href="href('projects', workspace.project)">{{ workspace.project }}</a></dd>
      <dt>{{ text.branch }}</dt>
      <dd class="mono">{{ workspace.branch }}</dd>
      <dt>{{ text.environmentColumn }}</dt>
      <dd><a :href="href('environments', environment.name)">{{ environment.name }}</a></dd>
      <dt>{{ text.state }}</dt>
      <dd><span class="badge" :data-state="workspace.state">{{ workspaceState[workspace.state] }}</span></dd>
      <dt>{{ text.url }}</dt>
      <dd>
        <span v-if="workspace.url === null">{{ text.noUrl }}</span>
        <template v-else>
          <a v-if="webLink(workspace.url)" :href="workspace.url" target="_blank" rel="noreferrer">{{ workspace.url }}</a>
          <span v-else>{{ workspace.url }}</span>
          <CopyButton :value="workspace.url" />
        </template>
      </dd>
      <template v-if="environment.status === 'ok' && host">
        <dt>{{ text.urlAnswer }}</dt>
        <dd><RouteProbe :client="client" :environment="environment.name" :host="host" /></dd>
      </template>
      <dt>{{ text.worktree }}</dt>
      <dd class="mono">{{ workspace.worktree }}</dd>
      <dt>{{ text.created }}</dt>
      <dd>{{ dateTime(workspace.created_at) }}, {{ workspace.created_by }}</dd>
    </dl>
  </div>

  <section aria-labelledby="workspace-containers">
    <h2 id="workspace-containers">{{ text.containersTitle }}</h2>
    <p v-if="containers === undefined" role="status">{{ text.loading }}</p>
    <p v-else-if="containers === null" class="detail">{{ text.containersUnknown }}</p>
    <p v-else-if="containers.length === 0" class="detail">{{ text.noContainer }}</p>
    <div v-else class="scroll" role="region" tabindex="0" :aria-label="text.containersTitle + ' de ' + workspace.slug">
      <table>
        <caption class="visually-hidden">{{ text.containersTitle }}</caption>
        <thead>
          <tr><th v-for="column in text.containerColumns" :key="column" scope="col">{{ column }}</th></tr>
        </thead>
        <tbody>
          <tr v-for="container in containers" :key="container.name">
            <th scope="row">{{ container.name }}</th>
            <td>{{ container.state }}</td>
            <td>{{ container.cpu_percent === null ? "—" : `${container.cpu_percent} %` }}</td>
            <td>
              {{ container.mem_bytes === null ? "—" : text.megabytes(container.mem_bytes) }}
              <template v-if="container.mem_limit_bytes !== null">/ {{ text.megabytes(container.mem_limit_bytes) }}</template>
            </td>
            <td>{{ container.pids ?? "—" }}</td>
            <td>
              {{ container.limits ? text.containerLimits(container.limits.cpus, container.limits.memory, container.limits.pids, container.limits.origin) : "—" }}
            </td>
          </tr>
        </tbody>
      </table>
    </div>
  </section>

  <section aria-labelledby="workspace-logs">
    <h2 id="workspace-logs">{{ text.logs }}</h2>
    <p v-if="logs === undefined" role="status">{{ text.loading }}</p>
    <p v-else-if="logs === null" class="detail">{{ text.logsUnknown }}</p>
    <p v-else-if="logs.length === 0" class="detail">{{ text.noLog }}</p>
    <!-- Output of the project's containers: plain text only, never markup. -->
    <pre v-else class="log" role="log" tabindex="0" :aria-label="text.logsLabel"><template v-for="(line, index) in logs" :key="index">{{ line.time }} {{ line.container }} {{ line.text + "\n" }}</template></pre>
  </section>
</template>
