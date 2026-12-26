<script setup lang="ts">
// Above a screen about an environment that does not answer or cannot be acted on: what it means
// and what to do. The reason as the core gives it stays below, for diagnosis.
import type { EnvironmentSnapshot } from "../data/types";
import ErrorHelp from "../documentation/ErrorHelp.vue";
import { dateTime } from "../format";
import { environmentName } from "../model";
import { text } from "../strings";

defineProps<{ environment: EnvironmentSnapshot }>();
</script>

<template>
  <div class="banner" :data-severity="environment.status === 'stale' ? 'danger' : 'warning'">
    <p v-if="environment.status === 'stale'">
      <strong>{{ text.unreachableTitle(environmentName(environment)) }}</strong>
      {{ text.unreachableWhatNext }}
      <template v-if="environment.last_contact">
        {{ text.staleSince }}
        <time :datetime="environment.last_contact">{{ dateTime(environment.last_contact) }}</time>.
      </template>
    </p>
    <p v-else>
      <strong>{{ text.incompatibleTitle(environmentName(environment)) }}</strong>
      {{ text.incompatibleWhatNext }}
    </p>
    <ErrorHelp :error="environment.status === 'stale' ? 'unreachable' : 'incompatible'" />
    <p v-if="environment.reason" class="detail mono">{{ environment.reason }}</p>
  </div>
</template>
