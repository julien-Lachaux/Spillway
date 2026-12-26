// What waits for the operator's approval, and how their key is used: given by the app to the
// screens that word it.
import { computed, inject, type ComputedRef, type InjectionKey, type Ref } from "vue";

import type { EnvironmentSnapshot, Unapproved } from "./data/types";
import { href } from "./route";
import { approvalText, text } from "./strings";

/** By environment name: the commands that wait for an approval. */
export type Waiting = Record<string, Unapproved[]>;

export const waitingKey: InjectionKey<Ref<Waiting>> = Symbol("waiting approvals");
/** The operator key comes from `ssh-agent`: no passphrase is asked. */
export const sshAgentKey: InjectionKey<Ref<boolean>> = Symbol("ssh-agent");

export const waitingOf = (environments: EnvironmentSnapshot[]): Waiting =>
  Object.fromEntries(
    environments.flatMap((e) => (e.name === null || !e.approvals?.length ? [] : [[e.name, e.approvals]])),
  );

/** The commands of one workspace that will not be launched. */
export function useWaiting(): (environment: string, slug: string) => string[] {
  const all = inject(waitingKey, undefined);
  return (environment, slug) =>
    (all?.value[environment] ?? []).filter((a) => a.workspaces.includes(slug)).map((a) => a.command);
}

/** What is asked before a workspace is removed: its script is not run without an approval. */
export function useRemoval() {
  const waiting = useWaiting();
  return (environment: string, slug: string) => ({
    title: text.removeTitle(slug),
    detail: text.removeDetail,
    ...(waiting(environment, slug).includes("workspace.down") && {
      warning: {
        title: approvalText.downTitle,
        detail: approvalText.downDetail,
        href: href("approvals"),
        link: approvalText.reviewFirst,
      },
    }),
  });
}

export function useSshAgent(): ComputedRef<boolean> {
  const chosen = inject(sshAgentKey, undefined);
  return computed(() => chosen?.value ?? false);
}

/** The code an action failed with: alone, or in brackets after a message. */
export function codeOf(error: unknown): string {
  const said = error instanceof Error ? error.message : String(error);
  return /(?:^|\()([a-z_]+)\)?$/.exec(said)?.[1] ?? "";
}

/** In words when the code is one of those of the operator key. */
export function explain(error: unknown): string {
  const said = error instanceof Error ? error.message : String(error);
  return approvalText.failures[codeOf(error)]?.(said) ?? said;
}
