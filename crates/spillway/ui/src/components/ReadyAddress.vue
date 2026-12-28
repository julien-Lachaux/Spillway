<script setup lang="ts">
// What was just started, ready to be tried: its address in large, and the button that opens it.
import { addressText } from "../strings";
import { webLink } from "../url";
import BaseBanner from "./BaseBanner.vue";
import CopyButton from "./CopyButton.vue";

defineProps<{ title: string; url: string }>();
defineSlots<{ default(): unknown; /** The ways out, after the main one. */ more?(): unknown }>();
</script>

<template>
  <BaseBanner severity="ok" class="ready-address">
    <p><strong>{{ title }}</strong> <slot /></p>
    <p class="mono where">{{ url }}</p>
    <p class="actions">
      <a v-if="webLink(url)" class="btn primary large" :href="url" target="_blank" rel="noreferrer">{{ addressText.open }}<span aria-hidden="true"> ↗</span>{{ " " }}<span class="visually-hidden">{{ addressText.opens }}</span></a>
      <CopyButton :value="url" :words="addressText.copy" />
      <slot name="more" />
    </p>
  </BaseBanner>
</template>
