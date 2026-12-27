<script setup lang="ts">
import type { EnvironmentStatus } from "../data/types";
import { environmentStatus } from "../strings";
import StatePill from "./StatePill.vue";

defineProps<{ status: EnvironmentStatus }>();
</script>

<template>
  <!-- Nothing is wrong there: the neutral sign. -->
  <StatePill v-bind="status === 'absent' ? { severity: 'none' } : { status }">{{ environmentStatus[status] }}</StatePill>
</template>
