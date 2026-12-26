<script setup lang="ts">
import type { RulePass } from "../data/types";
import { passReason, passResult, passState } from "../strings";

defineProps<{ pass: RulePass }>();
const severity = { done: "ok", failed: "danger", skipped: "warning" } as const;
</script>

<template>
  <span v-if="pass.result" class="badge" :data-severity="severity[pass.result]">{{ passResult[pass.result] }}</span>
  <span v-else-if="pass.state !== 'ended'" class="badge" :data-run="pass.state === 'queued' ? 'waiting' : 'running'">{{ passState[pass.state] }}</span>
  <template v-if="pass.reason && pass.reason !== 'done'">{{ " " }}<span class="detail">{{ passReason[pass.reason] ?? pass.reason }}</span></template>
</template>
