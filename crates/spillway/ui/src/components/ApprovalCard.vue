<script setup lang="ts">
import { computed, useId } from "vue";

import type { ToApprove } from "../data/types";
import { commandText } from "../model";
import { href } from "../route";
import { approvalText } from "../strings";
import BaseBanner from "./BaseBanner.vue";
import BaseButton from "./BaseButton.vue";
import BaseCard from "./BaseCard.vue";
import StatePill from "./StatePill.vue";

const props = defineProps<{ item: ToApprove }>();
defineEmits<{ approve: [] }>();

const id = useId();
/** The files whose lines are worth reading, or that cannot be shown. */
const read = computed(() => props.item.files.filter((f) => f.lines.length || f.omitted));
</script>

<template>
  <BaseCard class="approval" :aria-labelledby="id">
    <div class="approval-head">
      <h2 :id="id"><span class="mono">{{ item.command }}</span> · {{ item.project }}</h2>
      <BaseButton :name="approvalText.aloneName(item.command, item.project, item.environment)" @click="$emit('approve')">
        {{ approvalText.alone }}
      </BaseButton>
    </div>
    <dl>
      <dt>{{ approvalText.workspaces(item.workspaces.length) }}</dt>
      <dd>
        <template v-for="(slug, at) in item.workspaces" :key="slug">
          <template v-if="at">, </template><a class="inline" :href="href('workspaces', `${item.environment}/${slug}`)">{{ slug }}</a>
        </template>
        <template v-if="!item.workspaces.length">{{ approvalText.clone }}</template>
        <span class="detail">{{ approvalText.on(item.environment) }}</span>
      </dd>
      <dt>{{ approvalText.command }}</dt>
      <dd>
        <code>{{ commandText(item.argv) }}</code>
        <span v-if="item.argv_before" class="detail">{{ approvalText.before }} <code>{{ commandText(item.argv_before) }}</code></span>
      </dd>
      <dt>{{ approvalText.files }}</dt>
      <dd>
        <template v-if="!item.files.length">{{ approvalText.noFile }}</template>
        <ul v-else class="approval-files">
          <li v-for="file in item.files" :key="file.path">
            <span class="mono">{{ file.path }}</span>
            <span v-if="file.state === 'same'" class="detail">{{ approvalText.state.same }}</span>
            <StatePill v-else severity="warning">{{ approvalText.state[file.state] }}</StatePill>
            <span v-if="!file.exists" class="detail">{{ approvalText.absent }}</span>
          </li>
        </ul>
      </dd>
    </dl>
    <template v-for="file in read" :key="file.path">
      <h3>{{ (file.compared ? approvalText.changes : approvalText.content)(file.path) }}</h3>
      <BaseBanner v-if="file.omitted" severity="warning">
        <p><strong>{{ approvalText.omittedTitle }}</strong> {{ approvalText.omitted[file.omitted] }}</p>
        <p class="detail">SHA-256 : <code>{{ file.sha256 }}</code></p>
      </BaseBanner>
      <!-- Written by an agent: plain text only, never markup. -->
      <div v-else class="log diff" role="region" tabindex="0" :aria-label="(file.compared ? approvalText.changes : approvalText.content)(file.path)">
        <div v-for="(line, at) in file.lines" :key="at" :class="line.kind">
          <template v-if="line.kind === 'skipped'">{{ approvalText.skippedLines(line.count) }}</template>
          <template v-else>
            <span v-if="line.kind !== 'same'" class="visually-hidden">{{ approvalText.line[line.kind] }}</span>
            <span aria-hidden="true">{{ { same: "  ", added: "+ ", removed: "- " }[line.kind] }}</span>{{ line.text }}
          </template>
        </div>
      </div>
    </template>
    <p v-if="!read.length" class="detail">{{ item.argv_before ? approvalText.onlyCommand : approvalText.nothingToRead }}</p>
  </BaseCard>
</template>
