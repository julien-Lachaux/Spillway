<script setup lang="ts">
// The main button, always at the bottom right of its frame: a dialog (beside "Annuler") or guided
// steps. `back` is what goes back: at the left. In the flow without a frame.
// Out of its form there, so it names it with the `form` attribute.
import { inject } from "vue";

import { dialogFooter } from "./dialog";

const footer = inject(dialogFooter, null);
const inDialog = footer !== null;
defineSlots<{ default(): unknown; back?(): unknown }>();
</script>

<template>
  <p v-if="!inDialog" class="actions"><slot name="back" /><slot /></p>
  <template v-else-if="footer">
    <Teleport v-if="$slots.back" :to="footer.firstElementChild"><slot name="back" /></Teleport>
    <Teleport :to="footer"><slot /></Teleport>
  </template>
</template>
