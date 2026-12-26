<script setup lang="ts">
// The roles of an environment: a picture and a label each, never a colour alone.
import type { Role } from "../data/types";
import { role } from "../strings";

defineProps<{ roles: Role[] }>();

/** Drawings on a 24 by 24 grid. */
const paths: Record<Role, string> = {
  sensei: "M12 3l2.6 5.6 6 .7-4.5 4.1 1.2 6L12 16.4 6.7 19.4l1.2-6-4.5-4.1 6-.7z",
  dev: "M8 7l-5 5 5 5M16 7l5 5-5 5",
  runner: "M7 5l11 7-11 7z",
  orchestrator: "M12 6v5M6 17v-6h12v6M10 3h4v4h-4zM4 17h4v4H4zM16 17h4v4h-4z",
};
</script>

<template>
  <ul class="chips">
    <li v-for="name in roles" :key="name" class="chip" :data-role="name">
      <svg viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path :d="paths[name]" /></svg>
      {{ role[name] }}
    </li>
  </ul>
</template>
