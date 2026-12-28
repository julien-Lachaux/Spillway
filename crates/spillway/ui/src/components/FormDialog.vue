<script setup lang="ts">
// A creation form over the list it adds to. It stays a screen of its own address: closing goes back.
import {
  DialogClose,
  DialogContent,
  DialogOverlay,
  DialogPortal,
  DialogRoot,
  DialogTitle,
} from "reka-ui";
import { provide, shallowRef } from "vue";

import { text } from "../strings";
import { dialogFooter, useReveal } from "./dialog";
import BaseButton from "./BaseButton.vue";

defineProps<{ title: string }>();
const emit = defineEmits<{ close: [] }>();

/** Where the form puts its button: after "Annuler". */
const footer = shallowRef<HTMLElement | null>(null);
provide(dialogFooter, footer);
const reveal = useReveal();
</script>

<template>
  <DialogRoot :open="true" @update:open="(open) => open || emit('close')">
    <DialogPortal>
      <DialogOverlay class="overlay" />
      <!-- The screen shown next takes the focus itself. -->
      <DialogContent class="dialog form-dialog" :aria-describedby="undefined" @focusin="reveal" @close-auto-focus.prevent>
        <DialogTitle as="h1">{{ title }}</DialogTitle>
        <slot />
        <p ref="footer" class="dialog-actions">
          <span class="back"></span>
          <DialogClose as-child><BaseButton>{{ text.cancel }}</BaseButton></DialogClose>
        </p>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
