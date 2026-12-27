<script setup lang="ts">
// One group: its projects, its shared context, and where both are in place.
import { computed } from "vue";

import BaseBanner from "../components/BaseBanner.vue";
import BaseCard from "../components/BaseCard.vue";
import ContextSync from "../components/ContextSync.vue";
import PageHeader from "../components/PageHeader.vue";
import StatePill from "../components/StatePill.vue";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, KnownGroup } from "../data/types";
import { dateTime } from "../format";
import { agreed, repositoryName, type Project } from "../model";
import { href } from "../route";
import { groupText, text } from "../strings";

const props = defineProps<{
  client: DataClient;
  environments: EnvironmentSnapshot[];
  group: KnownGroup | null;
  projects: Project[];
}>();

/** `null` while the environments differ, or say nothing. */
const value = computed(() => props.group && agreed(props.group));
const members = computed(() => props.projects.filter((p) => p.group === props.group?.name));
const repositories = (project: Project) =>
  [...new Set(project.clones.map((c) => repositoryName(c.repository.remote)))].join(", ");
const answers = (name: string) => props.environments.some((e) => e.name === name && e.status === "ok");
</script>

<template>
  <p v-if="group === null" class="detail">{{ groupText.unknown }}</p>
  <template v-else>
    <PageHeader :subtitle="value?.description">
      <template #actions>
        <a class="btn" :href="href('groups', group.name, 'edit')" :aria-label="groupText.editName(group.name)">{{ groupText.edit }}</a>
      </template>
    </PageHeader>
    <BaseBanner v-if="group.values.length > 1" as="section" severity="warning" aria-labelledby="group-differ">
      <h2 id="group-differ">{{ groupText.differ }}</h2>
      <p>{{ groupText.differLead }}</p>
      <ul>
        <li v-for="one in group.values" :key="one.environments.join()">
          <strong>{{ groupText.heldBy(one.environments) }}</strong> : {{ one.description || groupText.noDescription }},
          <code v-if="one.context">{{ repositoryName(one.context) }}</code>
          <template v-else>{{ groupText.withoutContext }}</template>
        </li>
      </ul>
      <p><a class="btn" :href="href('groups', group.name, 'edit')">{{ groupText.choose }}</a></p>
    </BaseBanner>
    <section aria-labelledby="group-projects">
      <h2 id="group-projects">{{ groupText.projects }}</h2>
      <p v-if="members.length === 0" class="detail">{{ groupText.empty }}</p>
      <div v-else class="scroll" role="region" tabindex="0" :aria-label="groupText.caption(group.name)">
        <table>
          <caption class="visually-hidden">{{ groupText.caption(group.name) }}</caption>
          <thead>
            <tr><th v-for="column in groupText.columns" :key="column" scope="col">{{ column }}</th></tr>
          </thead>
          <tbody>
            <tr v-for="project in members" :key="project.id">
              <th scope="row"><a :href="href('projects', project.id)">{{ project.id }}</a></th>
              <td><code>{{ repositories(project) || text.unknown }}</code></td>
              <td>
                <span v-if="project.clones.length === 0" class="detail">{{ text.noClone }}</span>
                <span v-for="{ environment } in project.clones" :key="environment.name" class="clone">
                  <a :href="href('environments', environment.name)">{{ environment.name }}</a>
                  <span v-if="environment.status !== 'ok'" class="detail stale">{{ text.stale }}</span>
                </span>
              </td>
              <td>{{ project.workspaces.length }}</td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>

    <section aria-labelledby="group-context">
      <h2 id="group-context">{{ groupText.context }} <span class="detail">{{ groupText.optional }}</span></h2>
      <BaseCard as="div" class="summary">
        <p v-if="group.values.length > 1" class="detail">{{ groupText.chooseBefore }}</p>
        <template v-else-if="value?.context">
          <dl>
            <dt>{{ groupText.repository }}</dt>
            <dd class="mono">{{ repositoryName(value.context) }}</dd>
            <dt>{{ groupText.place }}</dt>
            <dd class="mono">{{ group.name }}/context/</dd>
            <dt>{{ groupText.inWorkspaces }}</dt>
            <dd>
              <StatePill severity="ok">{{ groupText.readOnly }}</StatePill>
              <p class="detail">{{ groupText.mounted }}</p>
            </dd>
            <dt>{{ groupText.content }}</dt>
            <dd>{{ groupText.contentDetail }}</dd>
          </dl>
          <p class="detail">{{ groupText.reviewed }}</p>
        </template>
        <p v-else class="detail">{{ groupText.noContext }}</p>
      </BaseCard>
    </section>

    <section v-if="group.places.length" aria-labelledby="group-places">
      <h2 id="group-places">{{ groupText.places }}</h2>
      <div class="scroll" role="region" tabindex="0" :aria-label="groupText.placesCaption(group.name)">
        <table>
          <caption class="visually-hidden">{{ groupText.placesCaption(group.name) }}</caption>
          <thead>
            <tr><th v-for="column in groupText.placeColumns" :key="column" scope="col">{{ column }}</th></tr>
          </thead>
          <tbody>
            <tr v-for="{ environment, state, context } in group.places" :key="environment">
              <th scope="row"><a :href="href('environments', environment)">{{ environment }}</a></th>
              <td>
                <StatePill :severity="state === 'same' ? 'ok' : 'warning'">{{ groupText.placeState[state] }}</StatePill>
                <span v-if="groupText.placeDetail[state]" class="detail">{{ groupText.placeDetail[state] }}</span>
              </td>
              <td>
                <template v-if="context">
                  <p>
                    {{ context.cloned ? groupText.cloned(context.commit) : groupText.notCloned }}
                    <span v-if="context.last_fetch" class="detail">{{ groupText.fetched(dateTime(context.last_fetch)) }}</span>
                  </p>
                  <ContextSync
                    v-if="value?.context && answers(environment)"
                    :client="client"
                    :environment="environment"
                    :group="group.name"
                    :context="value.context"
                    :cloned="context.cloned"
                  />
                  <code v-else-if="!value">{{ repositoryName(context.remote) }}</code>
                  <span v-else class="detail">{{ text.noActionStale }}</span>
                </template>
                <span v-else class="detail">{{ text.noGroup }}</span>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>
  </template>
</template>
