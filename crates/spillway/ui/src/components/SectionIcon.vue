<script setup lang="ts">
import type { Screen } from "../route";

defineProps<{ screen: Screen | "search" }>();

/** Line drawings on a 24 by 24 grid. */
const paths: Record<Screen | "search", string> = {
  overview: "M4 4h7v7H4zM13 4h7v4h-7zM13 11h7v9h-7zM4 14h7v6H4z",
  environments: "M4 5h16v6H4zM4 13h16v6H4zM7 8h2M7 16h2",
  groups: "M3 7h7l2 2h9v10H3zM7 4h7l2 2",
  projects: "M4 6h6l2 2h8v11H4z",
  workspaces: "M5 5h14v14H5zM9 9l3 3-3 3M13 15h3",
  runners: "M7 5l11 7-11 7z",
  orchestrator: "M12 4v5M6 15v-3h12v3M9 4h6v5H9zM3 15h6v5H3zM15 15h6v5h-6z",
  tasks: "M4 6l2 2 3-3M4 14l2 2 3-3M12 7h8M12 15h8",
  activity: "M3 12h4l3-7 4 14 3-7h4",
  notifications: "M6 16v-5a6 6 0 0 1 12 0v5l2 2H4zM10 21h4",
  journal: "M6 3h12v18H6zM9 8h6M9 12h6M9 16h4",
  configuration:
    "M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM12 3v3M12 18v3M3 12h3M18 12h3M5.6 5.6l2.2 2.2M16.2 16.2l2.2 2.2M18.4 5.6l-2.2 2.2M7.8 16.2l-2.2 2.2",
  search: "M11 5a6 6 0 1 0 0 12 6 6 0 0 0 0-12zM16 16l4 4",
};
</script>

<template>
  <svg class="icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path :d="paths[screen]" /></svg>
</template>
