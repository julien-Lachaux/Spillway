<script setup lang="ts">
// The button that sends a form: in the footer of its dialog, beside "Annuler", when it has one.
// Out of its form there, so it names it with the `form` attribute.
import { inject } from "vue";

import { dialogFooter } from "./dialog";

const footer = inject(dialogFooter, null);
const inDialog = footer !== null;
</script>

<template>
  <p v-if="!inDialog" class="actions"><slot /></p>
  <Teleport v-else-if="footer" :to="footer"><slot /></Teleport>
</template>
