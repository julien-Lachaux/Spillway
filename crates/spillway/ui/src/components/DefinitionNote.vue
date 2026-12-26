<script setup lang="ts">
// Says that the definition of a project is to be written or completed. Silent when GitHub cannot
// tell (no linked account, no access), and once a pull request does it.
import { onMounted, ref } from "vue";

import type { DataClient } from "../data/client";
import type { DefinitionStatus } from "../data/types";
import { href } from "../route";
import { briefText as say } from "../strings";

const props = defineProps<{ client: DataClient; repository: string }>();
const status = ref<DefinitionStatus | null>(null);

onMounted(async () => {
  status.value = await props.client.projectDefinition(props.repository).catch(() => null);
});
</script>

<template>
  <div v-if="status && !status.pending && (!status.defined || status.left)" class="banner split" data-severity="warning">
    <p>
      <strong>{{ status.defined ? say.left(status.left) : say.toWrite }}</strong><br />
      {{ status.defined ? say.draftDetail : say.toWriteDetail }}
    </p>
    <a class="btn primary" :href="href('brief', repository)">{{ status.defined ? say.complete : say.describe }}</a>
  </div>
</template>
