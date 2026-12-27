<script setup lang="ts">
import type { RulePass } from "../data/types";
import { passReason, passResult, passState } from "../strings";
import StatePill from "./StatePill.vue";

defineProps<{ pass: RulePass }>();
const severity = { done: "ok", failed: "danger", skipped: "warning" } as const;
</script>

<template>
  <StatePill v-if="pass.result" :severity="severity[pass.result]">{{ passResult[pass.result] }}</StatePill>
  <StatePill v-else-if="pass.state !== 'ended'" :run="pass.state === 'queued' ? 'waiting' : 'running'">{{ passState[pass.state] }}</StatePill>
  <template v-if="pass.reason && pass.reason !== 'done'">{{ " " }}<span class="detail">{{ passReason[pass.reason] ?? pass.reason }}</span></template>
</template>
