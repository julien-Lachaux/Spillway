<script setup lang="ts">
// On a remote orchestrator, only the operator account validates a level: their key is asked for,
// with the repository the validation is for, since that account cannot read the tasks.
import { usePerform } from "../actions";
import type { DataClient } from "../data/client";
import { approvalText, levelText } from "../strings";
import OperatorDialog from "./OperatorDialog.vue";

const props = defineProps<{
  client: DataClient;
  orchestrator: string;
  task: { id: string; title: string };
  level: number;
  repository: string;
  /** The task was created just before: giving up leaves it waiting. */
  created?: boolean;
}>();
const emit = defineEmits<{ close: [] }>();

const perform = usePerform();
const approve = (passphrase: string | undefined) =>
  perform(
    () =>
      props.client.approveTask(props.orchestrator, props.task.id, {
        repository: props.repository,
        ...(passphrase === undefined ? {} : { passphrase }),
      }),
    levelText.recorded,
  );
</script>

<template>
  <OperatorDialog
    :title="approvalText.levelTitle(task.title, level)"
    :lead="(created ? `${levelText.createdWaits} ` : '') + approvalText.levelLead(repository)"
    :label="approvalText.levelApprove"
    unlock="passphrase"
    :help="approvalText.helpLevel"
    :action="approve"
    @close="emit('close')"
  />
</template>
