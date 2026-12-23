<script setup lang="ts">
import { CollapsibleContent, CollapsibleRoot, CollapsibleTrigger } from "reka-ui";
import { computed, useId } from "vue";

import type { EnvironmentSnapshot } from "../data/types";
import { environmentStatus, text } from "../strings";
import WorkspaceTable from "./WorkspaceTable.vue";

const props = defineProps<{ environment: EnvironmentSnapshot }>();

const heading = useId();
const name = computed(() => props.environment.name ?? props.environment.address ?? "?");
const lastContact = computed(() =>
  props.environment.last_contact === null
    ? null
    : new Date(props.environment.last_contact).toLocaleString("fr-FR"),
);
</script>

<template>
  <section class="environment" :data-status="environment.status" :aria-labelledby="heading">
    <CollapsibleRoot :default-open="true">
      <header>
        <h2 :id="heading">
          <CollapsibleTrigger class="trigger">
            <span class="chevron" aria-hidden="true">▸</span>
            {{ name }}
          </CollapsibleTrigger>
        </h2>
        <span class="badge" :data-status="environment.status">
          {{ environmentStatus[environment.status] }}
        </span>
        <span class="detail">{{ environment.name === "local" ? text.local : environment.address }}</span>
        <span v-if="environment.version" class="detail">{{ text.version }} {{ environment.version }}</span>
        <span v-if="environment.workspaces" class="detail">
          {{ text.workspaces(environment.workspaces.length) }}
        </span>
      </header>
      <CollapsibleContent>
        <p v-if="environment.reason" class="reason">{{ environment.reason }}</p>
        <p v-if="environment.status !== 'ok' && environment.workspaces && lastContact" class="detail">
          {{ text.lastKnown }}
          <time :datetime="environment.last_contact ?? undefined">{{ lastContact }}</time>
        </p>
        <template v-if="environment.status !== 'unconfirmed'">
          <p v-if="environment.workspaces === null" class="detail">{{ text.unknownWorkspaces }}</p>
          <p v-else-if="environment.workspaces.length === 0" class="detail">{{ text.noWorkspace }}</p>
          <WorkspaceTable v-else :environment="name" :workspaces="environment.workspaces" />
        </template>
      </CollapsibleContent>
    </CollapsibleRoot>
  </section>
</template>
