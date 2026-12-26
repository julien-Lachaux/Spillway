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

import { provide } from "vue";

import { helpKey } from "../documentation/help";
import { text } from "../strings";

defineProps<{ title: string }>();
const emit = defineEmits<{ close: [] }>();
// The help panel is under the dialog.
provide(helpKey, null);
</script>

<template>
  <DialogRoot :open="true" @update:open="(open) => open || emit('close')">
    <DialogPortal>
      <DialogOverlay class="overlay" />
      <!-- The screen shown next takes the focus itself. -->
      <DialogContent class="dialog form-dialog" :aria-describedby="undefined" @close-auto-focus.prevent>
        <DialogTitle as="h1">{{ title }}</DialogTitle>
        <slot />
        <p class="dialog-actions">
          <DialogClose type="button">{{ text.cancel }}</DialogClose>
        </p>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
