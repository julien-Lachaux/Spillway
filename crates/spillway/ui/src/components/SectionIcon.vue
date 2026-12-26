<script setup lang="ts">
import type { Screen } from "../route";

defineProps<{ screen: Screen | "search" }>();

/** Line drawings on a 24 by 24 grid. */
const paths: Record<Screen | "search", string> = {
  overview: "M3 3h7v9H3zM14 3h7v5h-7zM14 12h7v9h-7zM3 16h7v5H3z",
  environments: "M4 4h16v6H4zM4 14h16v6H4zM7 7h.01M7 17h.01",
  groups: "M2 3h9v8H2zM13 3h9v8h-9zM7 13h10v8H7z",
  projects: "M3 6a2 2 0 012-2h4l2 2h8a2 2 0 012 2v9a2 2 0 01-2 2H5a2 2 0 01-2-2z",
  workspaces: "M21 8l-9-5-9 5v8l9 5 9-5zM3 8l9 5 9-5M12 13v8",
  runners: "M4 6h16M4 12h10M4 18h6M17 15l4 3-4 3z",
  orchestrator: "M5 5h14v14H5zM9 9h6v6H9zM9 2v3M15 2v3M9 19v3M15 19v3M2 9h3M2 15h3M19 9h3M19 15h3",
  tasks: "M4 6l2 2 3-3M4 14l2 2 3-3M12 7h8M12 15h8",
  activity: "M3 12h4l3-7 4 14 3-7h4",
  notifications: "M6 8a6 6 0 0112 0c0 7 3 9 3 9H3s3-2 3-9M10 21a2 2 0 004 0",
  journal: "M8 6h13M8 12h13M8 18h13M3 6h.01M3 12h.01M3 18h.01",
  rules: "M13 2L4 14h7l-1 8 9-12h-7z",
  configuration: "M4 6h10M18 6h2M4 12h2M10 12h10M4 18h12M14 6a2 2 0 104 0 2 2 0 00-4 0M6 12a2 2 0 104 0 2 2 0 00-4 0M16 18a2 2 0 104 0 2 2 0 00-4 0",
  docs: "M4 5a2 2 0 012-2h13v15H6a2 2 0 00-2 2zM4 20a2 2 0 002 1h13v-3M8 7h7M8 11h5",
  search: "M11 5a6 6 0 1 0 0 12 6 6 0 0 0 0-12zM16 16l4 4",
};
</script>

<template>
  <svg class="icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path :d="paths[screen]" /></svg>
</template>
