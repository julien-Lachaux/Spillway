<script setup lang="ts">
import BaseBanner from "../components/BaseBanner.vue";
import BaseButton from "../components/BaseButton.vue";
import BaseCard from "../components/BaseCard.vue";
import DataTable from "../components/DataTable.vue";
import PageHeader from "../components/PageHeader.vue";
import { computed, ref } from "vue";

import ActionButton from "../components/ActionButton.vue";
import { useSshAgent } from "../approvals";
import AddressLink from "../components/AddressLink.vue";
import BranchLink from "../components/BranchLink.vue";
import CopyButton from "../components/CopyButton.vue";
import IsolationWait from "../components/IsolationWait.vue";
import LevelApproval from "../components/LevelApproval.vue";
import LevelModels from "../components/LevelModels.vue";
import OpenButton from "../components/OpenButton.vue";
import PublishTask from "../components/PublishTask.vue";
import StatePill from "../components/StatePill.vue";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, TrackedTask } from "../data/types";
import { dateTime } from "../format";
import { topByDefault, topOf, useMatrix } from "../matrix";
import { cardUrl, executionEnvironment, phaseOf, repositoryOf, taskWorkspace } from "../model";
import { pullRequestUrl, taskBadge } from "../publication";
import { useGithub } from "../github";
import { href } from "../route";
import {
  levelName,
  levelText,
  pullRequestState,
  reviewState,
  taskStep,
  taskText,
  taskType,
  testResult,
  text,
  waitingReason,
  workspaceState,
} from "../strings";
import { isolationPlace } from "../trust";

// Everything an agent or a card wrote is shown as text only.
const props = defineProps<{
  client: DataClient;
  tracked: TrackedTask;
  environments: EnvironmentSnapshot[];
}>();

const task = computed(() => props.tracked.task);
const reachable = computed(
  () => props.environments.find((e) => e.name === props.tracked.orchestrator)?.status === "ok",
);
const github = useGithub();
const runsOn = computed(() => executionEnvironment(props.tracked));
const work = computed(() => taskWorkspace(props.tracked, props.environments));
/** A retry needs the task's workspace up, when it has one that is known to be down. */
const blocked = computed(() => {
  const found = work.value;
  return found?.reachable && found.workspace && found.workspace.state !== "running"
    ? text.retryBlocked
    : undefined;
});
const matrix = useMatrix(props.client);
/** An approval is only ever asked for the highest level, whatever the level of the task. */
const top = computed(() => matrix.value ? topOf(matrix.value) : 5);
const byDefault = computed(() =>
  matrix.value ? topByDefault(matrix.value, task.value.project, task.value.agent) : null,
);
const remote = computed(() => props.tracked.orchestrator !== "local");
const repository = computed(() =>
  repositoryOf(task.value.project, props.environments.flatMap((e) => e.repositories ?? [])),
);
const sshAgent = useSshAgent();
const asking = ref(false);
const isolation = computed(() => isolationPlace(props.tracked, props.environments));
const card = computed(() => (task.value.card ? cardUrl(task.value.card.id) : null));
const phase = computed(() => phaseOf(task.value));
const pullRequest = computed(() => pullRequestUrl(props.tracked, props.environments));
/** The lines of one report, not separate remarks. A terminal leaves long runs of empty ones. */
const remarks = computed(() =>
  (task.value.review?.remarks ?? []).join("\n").replace(/\n(?:[^\S\n]*\n){2,}/g, "\n\n").trim(),
);
const files = computed(() => task.value.result?.files ?? []);
const sum = (key: "added" | "removed") => files.value.reduce((total, f) => total + f[key], 0);
</script>

<template>
  <PageHeader>
    <template #state><StatePill :task="taskBadge(task).look">{{ taskBadge(task).label }}</StatePill></template>
    <template #subtitle>{{ task.project }} · <span class="mono">{{ task.branch ?? "—" }}</span></template>
    <template v-if="reachable" #actions>
      <ActionButton
        v-if="task.state === 'failed'"
        :label="text.retryTaskName"
        tone="primary"
        :done="text.retried"
        :blocked="blocked"
        :action="() => client.retryTask(tracked.orchestrator, task.id)"
      />
      <ActionButton
        v-if="['waiting', 'running', 'review'].includes(task.state)"
        :label="text.stopTask"
        tone="danger"
        :done="text.stopped"
        :confirm="{ title: text.stopTitle(task.title), detail: text.stopDetail }"
        :action="() => client.stopTask(tracked.orchestrator, task.id)"
      />
    </template>
  </PageHeader>

  <PublishTask v-if="phase" :client="client" :tracked="tracked" :environments="environments" :reachable="reachable" />
  <BaseBanner v-if="task.state === 'failed'">
    <p><strong>{{ text.taskFailedTitle }}</strong></p>
    <p v-if="task.error">{{ task.error }}</p>
  </BaseBanner>
  <p v-else-if="task.error" class="reason">{{ task.error }}</p>
  <BaseBanner v-if="task.waiting_reason === 'approval'" class="level-box" severity="warning">
    <p><strong>{{ text.level5Title }}</strong></p>
    <p>{{ text.waitsFor(waitingReason[task.waiting_reason]) }}</p>
    <p v-if="task.level < top">{{ levelText.movedUp(task.level, top) }}</p>
    <p>{{ levelText.approveAllows(top) }}</p>
    <p v-if="remote && repository">{{ levelText.remote(repository) }}</p>
    <LevelModels :matrix="matrix" :level="top" :project="task.project" />
    <p v-if="byDefault">{{ levelText.noLower }}</p>
    <p v-else-if="task.level >= top">{{ levelText.lowerDoes(top - 1, top) }}</p>
    <p v-if="matrix === null && task.level < top">{{ levelText.approveNeedsMatrix }}</p>
    <div v-if="reachable" class="level-actions">
      <template v-if="matrix || task.level >= top">
        <BaseButton v-if="remote && repository && !sshAgent" look="primary" @click="asking = true">
          {{ text.approveLevel5 }}
        </BaseButton>
        <ActionButton
          v-else
          :label="text.approveLevel5"
          tone="primary"
          :blocked="remote && !repository ? levelText.noRepository : undefined"
          :done="remote ? levelText.recorded : text.approved"
          :action="() => client.approveTask(tracked.orchestrator, task.id, remote ? { repository: repository! } : undefined)"
        />
      </template>
      <ActionButton
        v-if="task.level >= top && !byDefault"
        :label="levelText.lower(top - 1)"
        :done="levelText.lowered(top - 1)"
        :confirm="{ title: levelText.lowerTitle(task.title, top - 1), detail: levelText.lowerDetail }"
        :action="() => client.lowerTaskLevel(tracked.orchestrator, task.id, top - 1)"
      />
    </div>
  </BaseBanner>
  <IsolationWait v-else-if="isolation" :client="client" :tracked="tracked" :place="isolation" :top="top" />
  <BaseBanner v-else-if="task.waiting_reason && !phase" severity="warning">
    <p><strong>{{ taskText.waitingTitle }}</strong></p>
    <p>{{ text.waitsFor(waitingReason[task.waiting_reason]) }}</p>
  </BaseBanner>
  <BaseBanner v-if="task.state === 'review' && task.review && !phase" severity="warning">
    <p><strong>{{ text.reviewWaitingTitle }}</strong></p>
    <p>{{ text.reviewWaiting(task.review.reviewer) }}</p>
  </BaseBanner>

  <LevelApproval
    v-if="asking && repository"
    :client="client"
    :orchestrator="tracked.orchestrator"
    :task="task"
    :level="top"
    :repository="repository"
    @close="asking = false"
  />

  <div class="columns">
    <div>
      <BaseCard aria-labelledby="task-instructions">
        <h2 id="task-instructions">{{ text.instructions }}</h2>
        <pre class="prose" tabindex="0" role="group" aria-labelledby="task-instructions">{{ task.instructions }}</pre>
      </BaseCard>

      <BaseCard aria-labelledby="task-progress">
        <div class="card-head">
          <h2 id="task-progress">{{ text.progress }}</h2>
          <span class="detail">{{ text.percent(task.progress.percent) }}</span>
        </div>
        <progress max="100" :value="task.progress.percent" :data-task="task.state" :aria-label="text.progressBar"></progress>
        <ul v-if="task.progress.done.length || task.progress.current" class="checklist">
          <li v-for="(step, index) in task.progress.done" :key="index" data-done>
            <span aria-hidden="true">✓</span> {{ taskStep[step] ?? step }} <span class="visually-hidden">{{ text.stepFinished }}</span>
          </li>
          <li v-if="task.progress.current">
            <span aria-hidden="true">○</span> {{ taskStep[task.progress.current] ?? task.progress.current }} <span class="visually-hidden">{{ text.stepCurrent }}</span>
          </li>
        </ul>
      </BaseCard>

      <BaseCard aria-labelledby="task-log">
        <h2 id="task-log">{{ text.taskLog }}</h2>
        <div v-if="task.log.length" class="log" role="log" tabindex="0" aria-labelledby="task-log">
          <div v-for="(entry, index) in task.log" :key="index">
            <time :datetime="entry.at">{{ dateTime(entry.at) }}</time> {{ entry.message }}
          </div>
        </div>
        <p v-else class="detail">{{ text.noTaskLog }}</p>
      </BaseCard>

      <BaseCard aria-labelledby="task-result">
        <h2 id="task-result">{{ text.result }}</h2>
        <template v-if="task.result">
          <dl>
            <dt>{{ text.filesChanged }}</dt>
            <dd class="totals">
              {{ files.length }} (<span class="added">+{{ sum("added") }}</span> <span class="removed">−{{ sum("removed") }}</span>)
            </dd>
            <dt>{{ text.tests }}</dt>
            <dd>{{ testResult(task.result.tests) }}</dd>
          </dl>
          <details v-if="files.length" open>
            <summary>{{ text.filesDetail }}</summary>
            <ul>
              <li v-for="file in files" :key="file.path">
                <code>{{ file.path }}</code> {{ text.fileChange(file.added, file.removed) }}
              </li>
            </ul>
          </details>
        </template>
        <p v-else class="detail">{{ text.noResultYet }}</p>
      </BaseCard>
    </div>

    <div>
      <BaseCard aria-labelledby="task-links">
        <h2 id="task-links">{{ text.links }}</h2>
        <dl>
          <dt>{{ text.trelloCard }}</dt>
          <dd>
            <template v-if="task.card">
              <a v-if="card" :href="card" target="_blank" rel="noreferrer">{{ task.card.title }}<span aria-hidden="true"> ↗</span></a>
              <span v-else>{{ task.card.title }}</span>
              <CopyButton v-if="card" :value="card" />
              {{ " " }}
              <span class="detail">{{ text.cardList(task.card.list, task.card.id) }}</span>
            </template>
            <span v-else class="detail">{{ text.noCardLinked }}</span>
          </dd>
          <dt>{{ text.pullRequest }}</dt>
          <dd>
            <template v-if="task.pull_request">
              <a v-if="pullRequest" :href="pullRequest" target="_blank" rel="noreferrer">#{{ task.pull_request.number }} {{ task.pull_request.title }}<span aria-hidden="true"> ↗</span></a>
              <template v-else>#{{ task.pull_request.number }} {{ task.pull_request.title }}</template>
              {{ " " }}
              <span class="detail">{{ pullRequestState[task.pull_request.state] ?? task.pull_request.state }}</span>
            </template>
            <span v-else class="detail">{{ text.noPullRequest }}</span>
          </dd>
          <dt>{{ text.reviewUrl }}</dt>
          <dd>
            <template v-if="work">
              <template v-if="work.workspace?.url">
                <AddressLink :url="work.workspace.url" />
                {{ " " }}
                <OpenButton v-if="work.reachable" :client="client" :environment="work.environment" :workspace="work.workspace" />
              </template>
              <span class="detail review-on">{{ text.reviewOn(work.slug, work.environment) }}</span>
            </template>
            <span v-else class="detail">{{ text.noReviewWorkspace }}</span>
          </dd>
        </dl>
      </BaseCard>

      <BaseCard aria-labelledby="task-review">
        <h2 id="task-review">{{ text.review }}</h2>
        <dl v-if="task.review">
          <dt>{{ text.reviewer }}</dt>
          <dd>{{ task.review.reviewer }}</dd>
          <dt>{{ text.state }}</dt>
          <dd>
            <StatePill :severity="task.review.state === 'accepted' ? 'ok' : 'warning'">{{ reviewState(task.review.state) }}</StatePill>
          </dd>
          <template v-if="remarks">
            <dt id="task-remarks" class="whole">{{ text.remarks }}</dt>
            <dd class="whole"><pre class="prose" tabindex="0" role="group" aria-labelledby="task-remarks">{{ remarks }}</pre></dd>
          </template>
        </dl>
        <p v-else class="detail">{{ text.notInReview }}</p>
      </BaseCard>

      <BaseCard aria-labelledby="task-details">
        <h2 id="task-details">{{ text.details }}</h2>
        <dl>
          <dt>{{ text.project }}</dt>
          <dd><a :href="href('projects', task.project)">{{ task.project }}</a></dd>
          <dt>{{ text.type }}</dt>
          <dd>{{ taskType[task.type] ?? task.type }}</dd>
          <dt>{{ text.level }}</dt>
          <dd>{{ levelName[task.level - 1] ?? task.level }}</dd>
          <dt>{{ text.model }}</dt>
          <dd>{{ task.model ?? text.noModel }}</dd>
          <dt>{{ text.environmentColumn }}</dt>
          <dd>
            <a v-if="runsOn" :href="href('environments', runsOn)">{{ runsOn }}</a>
            <span v-else>{{ text.automatic }}</span>
          </dd>
          <dt>{{ text.branch }}</dt>
          <dd>
            <BranchLink v-if="task.branch" :branch="task.branch" v-bind="github.taskBranch(runsOn, task)" />
            <template v-else>—</template>
          </dd>
          <dt>{{ text.workspace }}</dt>
          <dd>
            <template v-if="task.workspace && runsOn">
              <a :href="href('workspaces', `${runsOn}/${task.workspace}`)">{{ task.workspace }}</a>
              {{ " " }}
              <StatePill v-if="work?.workspace && work.slug === task.workspace" :state="work.workspace.state">{{ workspaceState[work.workspace.state] }}</StatePill>
            </template>
            <span v-else class="detail">{{ task.workspace ?? text.noWorkspaceYet }}</span>
          </dd>
          <dt>{{ text.created }}</dt>
          <dd>{{ dateTime(task.created_at) }}</dd>
          <dt>{{ text.started }}</dt>
          <dd>{{ task.started_at ? dateTime(task.started_at) : text.notStarted }}</dd>
        </dl>
      </BaseCard>

      <BaseCard aria-labelledby="task-attempts">
        <h2 id="task-attempts">{{ text.attempts }}</h2>
        <DataTable v-if="task.attempts.length" bare :caption="text.attempts" :columns="text.attemptColumns">
          <tr v-for="attempt in task.attempts" :key="attempt.number">
            <th scope="row">{{ attempt.number }}</th>
            <td>{{ attempt.model }}</td>
            <td>{{ testResult(attempt.tests) }}</td>
          </tr>
        </DataTable>
        <p v-else class="detail">{{ text.noAttempt }}</p>
        <p class="detail">{{ text.attemptNote }}</p>
      </BaseCard>
    </div>
  </div>
</template>

<style scoped>
.columns {
  display: grid;
  grid-template-columns: minmax(0, 3fr) minmax(0, 2fr);
  gap: 12px;
  align-items: start;
  margin-top: 12px;
}

@container content (max-width: 820px) {
  .columns {
    grid-template-columns: minmax(0, 1fr);
  }
}

progress {
  --fill: var(--color-ok);
}

progress[data-task="running"],
progress[data-task="waiting"] {
  --fill: var(--color-accent);
}

progress[data-task="failed"] {
  --fill: var(--color-danger);
}

.columns > div {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 12px;
  min-width: 0;
}

/* The gap of the grid is the space between cards: not the margin of a section on top of it. */
.columns > div > section {
  margin-top: 0;
}

.checklist {
  margin: 0;
  padding: 0;
  list-style: none;
}

.checklist li {
  padding: 3px 0;
}

.checklist [data-done] > [aria-hidden] {
  color: var(--color-ok);
}

/* A long text under its label, not in the narrow column beside it. */
.whole {
  grid-column: 1 / -1;
}

/* A line of its own: what the button says about itself comes just before. */
.review-on {
  display: block;
}

/* Why "Ouvrir" is off, apart from the button. */
dd :deep(.action > .detail) {
  margin-left: 6px;
}

.added {
  color: var(--color-ok);
}

.removed {
  color: var(--color-danger);
}
</style>
