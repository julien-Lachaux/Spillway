<script setup lang="ts">
// After an error: what the troubleshooting page says about it, if it knows it.
import { computed, onMounted, ref, useTemplateRef } from "vue";

import { text } from "../strings";
import { useHelp } from "./help";
import { helpForError } from "./topics";

const props = defineProps<{ code: string | null; words?: string | null }>();
const help = useHelp();
const about = computed(() => help && helpForError(props.code, props.words));

/**
 * The panel opens under a dialog, which keeps the focus and the pointer: no button there. The
 * document is asked, not the component above, so that a new dialog needs nothing to say so.
 */
const place = useTemplateRef("place");
const reachable = ref(false);
onMounted(() => (reachable.value = place.value?.closest("[role=dialog], [role=alertdialog]") === null));
</script>

<template>
  <span ref="place">
    <button v-if="about && reachable" type="button" class="ghost error-help" @click="help?.(about)">{{ text.whatToDo }}</button>
  </span>
</template>
