<script setup lang="ts">
import { computed } from "vue";

import ActionButton from "../components/ActionButton.vue";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, TrackedTask } from "../data/types";
import { dateTime } from "../format";
import { href } from "../route";
import { taskState, text, waitingReason } from "../strings";

// Everything an agent or a card wrote is shown as text only.
const props = defineProps<{
  client: DataClient;
  tracked: TrackedTask;
  environments: EnvironmentSnapshot[];
}>();

const reachable = computed(
  () => props.environments.find((e) => e.name === props.tracked.orchestrator)?.status === "ok",
);
</script>

<template>
  <p><a :href="href('tasks')">{{ text.allTasks }}</a></p>
  <p class="status-line">
    <span class="badge">{{ taskState[tracked.task.state] }}</span>
    <span v-if="tracked.task.waiting_reason" class="detail">{{ text.waitsFor(waitingReason[tracked.task.waiting_reason]) }}</span>
  </p>
  <p v-if="tracked.task.error" class="reason">{{ tracked.task.error }}</p>
  <p v-if="reachable" class="actions">
    <ActionButton
      v-if="tracked.task.waiting_reason === 'approval'"
      :label="text.approveTask"
      tone="primary"
      :done="text.approved"
      :action="() => client.approveTask(tracked.orchestrator, tracked.task.id)"
    />
    <ActionButton
      v-if="tracked.task.state === 'failed'"
      :label="text.retryTask"
      tone="primary"
      :done="text.retried"
      :action="() => client.retryTask(tracked.orchestrator, tracked.task.id)"
    />
    <ActionButton
      v-if="['waiting', 'running', 'review'].includes(tracked.task.state)"
      :label="text.stopTask"
      tone="danger"
      :done="text.stopped"
      :confirm="{ title: text.stopTitle(tracked.task.title), detail: text.stopDetail }"
      :action="() => client.stopTask(tracked.orchestrator, tracked.task.id)"
    />
  </p>

  <div class="card">
    <dl>
      <dt>{{ text.project }}</dt>
      <dd><a :href="href('projects', tracked.task.project)">{{ tracked.task.project }}</a></dd>
      <dt>{{ text.level }}</dt>
      <dd>{{ tracked.task.level }}</dd>
      <dt>{{ text.agent }}</dt>
      <dd>{{ tracked.task.agent }}</dd>
      <dt>{{ text.model }}</dt>
      <dd>{{ tracked.task.model ?? text.noModel }}</dd>
      <dt>{{ text.branch }}</dt>
      <dd class="mono">{{ tracked.task.branch ?? "—" }}</dd>
      <dt>{{ text.workspace }}</dt>
      <dd class="mono">{{ tracked.task.workspace ?? "—" }}</dd>
      <dt>{{ text.created }}</dt>
      <dd>{{ dateTime(tracked.task.created_at) }}</dd>
      <template v-if="tracked.task.pull_request">
        <dt>{{ text.pullRequest }}</dt>
        <dd>#{{ tracked.task.pull_request.number }} · {{ tracked.task.pull_request.title }} · {{ tracked.task.pull_request.state }}</dd>
      </template>
      <template v-if="tracked.task.card">
        <dt>{{ text.card }}</dt>
        <dd>{{ tracked.task.card.title }} · {{ tracked.task.card.list }}</dd>
      </template>
      <template v-if="tracked.task.review">
        <dt>{{ text.review }}</dt>
        <dd>{{ tracked.task.review.reviewer }} · {{ tracked.task.review.state }}</dd>
      </template>
    </dl>
  </div>

  <section aria-labelledby="task-instructions">
    <h2 id="task-instructions">{{ text.instructions }}</h2>
    <pre class="log" tabindex="0" role="group" aria-labelledby="task-instructions">{{ tracked.task.instructions }}</pre>
  </section>

  <section aria-labelledby="task-progress">
    <h2 id="task-progress">{{ text.progress }}</h2>
    <p>{{ text.percent(tracked.task.progress.percent) }}</p>
    <ul v-if="tracked.task.progress.done.length">
      <li v-for="(step, index) in tracked.task.progress.done" :key="index">{{ step }}</li>
    </ul>
    <p v-if="tracked.task.progress.current" class="detail">{{ text.current }} : {{ tracked.task.progress.current }}</p>
  </section>

  <section v-if="tracked.task.result" aria-labelledby="task-result">
    <h2 id="task-result">{{ text.result }}</h2>
    <ul>
      <li v-for="file in tracked.task.result.files" :key="file.path">
        <code>{{ file.path }}</code> {{ text.fileChange(file.added, file.removed) }}
      </li>
    </ul>
  </section>

  <section v-if="tracked.task.attempts.length" aria-labelledby="task-attempts">
    <h2 id="task-attempts">{{ text.attempts }}</h2>
    <ul>
      <li v-for="attempt in tracked.task.attempts" :key="attempt.number">
        {{ text.attempt(attempt.number, attempt.model, attempt.outcome ?? text.current) }}
      </li>
    </ul>
  </section>

  <section v-if="tracked.task.log.length" aria-labelledby="task-log">
    <h2 id="task-log">{{ text.taskLog }}</h2>
    <ul>
      <li v-for="(entry, index) in tracked.task.log" :key="index">
        <time :datetime="entry.at">{{ dateTime(entry.at) }}</time> {{ entry.message }}
      </li>
    </ul>
  </section>
</template>
