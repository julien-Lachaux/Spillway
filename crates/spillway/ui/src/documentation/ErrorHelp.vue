<script setup lang="ts">
// After an error: what the troubleshooting page says about it, if it knows it.
import { computed } from "vue";

import { text } from "../strings";
import { useHelp } from "./help";
import { helpForError } from "./topics";

const props = defineProps<{ error: string }>();
const help = useHelp();
const about = computed(() => help && helpForError(props.error));
</script>

<template>
  <button v-if="about" type="button" class="ghost error-help" @click="help?.(about)">{{ text.whatToDo }}</button>
</template>
