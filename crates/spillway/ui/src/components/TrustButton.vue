<script setup lang="ts">
// « Déclarer fiable… » outside the page of the environment: the same confirmation.
import { shallowRef } from "vue";

import type { DataClient } from "../data/client";
import type { TrustedRepository } from "../data/types";
import { trustText as words } from "../strings";
import { asked, type Mode, type Place } from "../trust";
import TrustDialog from "./TrustDialog.vue";

defineProps<{ client: DataClient; place: Place; mode: Mode; tone: "primary" | "ghost" }>();

/**
 * What was asked about: what is confirmed must stay what was read, and the clone a task waits for may
 * change with the next reading.
 */
const open = shallowRef<{ environment: Place["environment"]; repository: TrustedRepository } | null>(null);
</script>

<template>
  <button
    type="button"
    :class="tone"
    aria-haspopup="dialog"
    :aria-label="words.trustName(asked(place, mode).repository, place.environment.name)"
    @click="open = { environment: place.environment, repository: asked(place, mode) }"
  >
    {{ words.trust }}
  </button>
  <TrustDialog
    v-if="open"
    :client="client"
    :environment="open.environment"
    :repository="open.repository"
    :running="0"
    @close="open = null"
  />
</template>
