<script setup lang="ts">
// The SIL Open Font License travels with the fonts: its text is part of the built
// application, where it can be read.
import mono from "@fontsource/ibm-plex-mono/LICENSE?raw";
import sans from "@fontsource/ibm-plex-sans/LICENSE?raw";
import display from "@fontsource/rubik/LICENSE?raw";

import { settingsText } from "../strings";

const licences = [
  { font: "IBM Plex Sans", licence: sans },
  { font: "IBM Plex Mono", licence: mono },
  { font: "Rubik", licence: display },
];
</script>

<template>
  <h3>{{ settingsText.fontLicences }}</h3>
  <details v-for="{ font, licence } in licences" :key="font">
    <summary>{{ settingsText.fontLicence(font) }}</summary>
    <pre class="log" role="region" tabindex="0" :aria-label="settingsText.fontLicence(font)">{{ licence }}</pre>
  </details>
</template>
