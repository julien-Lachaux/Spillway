<script setup lang="ts">
import EnvironmentSection from "../components/EnvironmentSection.vue";
import type { EnvironmentSnapshot } from "../data/types";
import { environmentName } from "../model";

defineProps<{ environments: EnvironmentSnapshot[] }>();
</script>

<template>
  <EnvironmentSection
    v-for="environment in environments"
    :key="environmentName(environment)"
    :environment="environment"
  />
</template>
