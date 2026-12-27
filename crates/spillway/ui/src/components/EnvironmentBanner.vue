<script setup lang="ts">
// Above a screen about an environment that does not answer or cannot be acted on: what it means
// and what to do. The reason as the core gives it stays below, for diagnosis.
import type { EnvironmentSnapshot } from "../data/types";
import ErrorHelp from "../documentation/ErrorHelp.vue";
import { dateTime } from "../format";
import { environmentReason } from "../failure";
import { environmentName } from "../model";
import { text } from "../strings";
import BaseBanner from "./BaseBanner.vue";
import TechnicalDetail from "./TechnicalDetail.vue";

defineProps<{ environment: EnvironmentSnapshot }>();
</script>

<template>
  <BaseBanner :severity="environment.status === 'stale' ? 'danger' : 'warning'">
    <p v-if="environment.status === 'stale'">
      <strong>{{ text.unreachableTitle(environmentName(environment)) }}</strong>
      <!-- A machine that answered is not to be switched on. -->
      {{ environment.code && environment.code !== "unreachable" ? environmentReason(environment) : text.unreachableWhatNext }}
      <template v-if="environment.last_contact">
        {{ text.staleSince }}
        <time :datetime="environment.last_contact">{{ dateTime(environment.last_contact) }}</time>.
      </template>
    </p>
    <p v-else>
      <strong>{{ text.incompatibleTitle(environmentName(environment)) }}</strong>
      {{ text.incompatibleWhatNext }}
    </p>
    <ErrorHelp :code="environment.status === 'stale' ? (environment.code ?? 'unreachable') : 'incompatible_contract'" :words="environment.reason" />
    <p v-if="environment.reason"><TechnicalDetail :words="environment.reason" /></p>
  </BaseBanner>
</template>
