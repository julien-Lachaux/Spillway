<script setup lang="ts">
// A fact about the whole screen: a bold title, then what to do. One that appears after an action
// takes a `role`: "alert" for an error, "status" for an information.
withDefaults(
  defineProps<{
    as?: "div" | "p" | "section";
    severity?: "danger" | "warning" | "info" | "ok";
    /** The action stands at the end of the line, not under the text. */
    split?: boolean;
  }>(),
  { as: "div", severity: "danger" },
);
</script>

<template>
  <component :is="as" class="banner" :class="{ split }" :data-severity="severity"><slot /></component>
</template>
