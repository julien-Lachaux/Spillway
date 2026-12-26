<script setup lang="ts">
// Why something failed: a sentence that is announced, then the words of the core, not translated,
// for whoever looks for the cause.
import ErrorHelp from "../documentation/ErrorHelp.vue";
import type { Explained } from "../failure";
import TechnicalDetail from "./TechnicalDetail.vue";

defineProps<{ failure: Explained }>();
</script>

<template>
  <span class="failure">
    <span role="alert" class="reason">{{ failure.text }}</span>
    <TechnicalDetail v-if="failure.detail" :words="failure.detail" />
    <ErrorHelp v-if="failure.code" :code="failure.code" :words="failure.detail" />
  </span>
</template>
