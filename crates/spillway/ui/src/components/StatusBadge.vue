<script setup lang="ts">
import type { EnvironmentStatus } from "../data/types";
import { environmentStatus } from "../strings";
import StatePill from "./StatePill.vue";

defineProps<{ status: EnvironmentStatus }>();
</script>

<template>
  <StatePill :status="status">{{ environmentStatus[status] }}</StatePill>
</template>
