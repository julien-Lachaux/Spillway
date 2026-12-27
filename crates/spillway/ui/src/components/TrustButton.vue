<script setup lang="ts">
// « Déclarer fiable… » outside the page of the environment: the same confirmation.
import { ref } from "vue";

import type { DataClient } from "../data/client";
import { trustText as words } from "../strings";
import { asked, type Mode, type Place } from "../trust";
import TrustDialog from "./TrustDialog.vue";

defineProps<{ client: DataClient; place: Place; mode: Mode; tone: "primary" | "ghost" }>();

const open = ref(false);
</script>

<template>
  <button
    type="button"
    :class="tone"
    aria-haspopup="dialog"
    :aria-label="words.trustName(asked(place, mode).repository, place.environment.name)"
    @click="open = true"
  >
    {{ words.trust }}
  </button>
  <TrustDialog
    v-if="open"
    :client="client"
    :environment="place.environment"
    :repository="asked(place, mode)"
    :running="0"
    @close="open = false"
  />
</template>
