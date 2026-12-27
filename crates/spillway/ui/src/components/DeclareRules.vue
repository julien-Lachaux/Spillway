<script setup lang="ts">
// How a project says which rulesets it expects: a text to copy, nothing is written for it.
import {
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogOverlay,
  DialogPortal,
  DialogRoot,
  DialogTitle,
  DialogTrigger,
} from "reka-ui";
import { computed, ref } from "vue";

import { rulesTemplate } from "../rulesets";
import { rulesetText as words } from "../strings";
import BaseButton from "./BaseButton.vue";

const props = defineProps<{ branch: string }>();

const template = computed(() => rulesTemplate(props.branch));
const said = ref("");

async function copy(): Promise<void> {
  said.value = "";
  try {
    await navigator.clipboard.writeText(template.value);
    said.value = words.templateCopied;
  } catch {
    said.value = words.copyFailed;
  }
}
</script>

<template>
  <DialogRoot @update:open="said = ''">
    <DialogTrigger as-child><BaseButton>{{ words.declare }}</BaseButton></DialogTrigger>
    <DialogPortal>
      <DialogOverlay class="overlay" />
      <DialogContent class="dialog">
        <DialogTitle>{{ words.declare }}</DialogTitle>
        <DialogDescription>{{ words.declareLead }}</DialogDescription>
        <pre class="log" role="region" tabindex="0" :aria-label="words.template">{{ template }}</pre>
        <p class="detail">{{ words.templateNote }}</p>
        <p role="status">{{ said }}</p>
        <p class="dialog-actions">
          <DialogClose as-child><BaseButton>{{ words.close }}</BaseButton></DialogClose>
          <BaseButton look="primary" @click="copy">{{ words.copyTemplate }}</BaseButton>
        </p>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
