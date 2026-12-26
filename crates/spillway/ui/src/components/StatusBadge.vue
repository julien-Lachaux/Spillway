<script setup lang="ts">
import type { EnvironmentStatus } from "../data/types";
import { environmentStatus } from "../strings";

defineProps<{ status: EnvironmentStatus }>();
</script>

<template>
  <span class="badge" :data-status="status">{{ environmentStatus[status] }}</span>
</template>
