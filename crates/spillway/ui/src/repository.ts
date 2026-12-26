// What a repository still lacks on GitHub, and how it is read.
import { computed, onMounted, onUnmounted, ref, shallowRef, watch, type Ref } from "vue";

import type { DataClient } from "./data/client";
import type { KeyState, RepositorySettings } from "./data/types";
import { CommandFailure, explain, type Explained } from "./failure";
import type { Project } from "./model";
import { needsFix } from "./rulesets";

/** The deploy key of one clone. */
export interface CloneKey {
  environment: string;
  /** Its identifier there. */
  project: string;
  /** `null`: the environment does not answer, or was not asked yet. */
  state: KeyState | null;
}

export const repositorySteps = ["access", "key", "rules", "branch"] as const;
export type RepositoryStep = (typeof repositorySteps)[number];
/** `unknown`: could not be verified, which is neither good nor something to do. */
export type StepState = "done" | "todo" | "unknown";

/** `owner/repo` of the clones of a project on GitHub. */
export const repositoriesOf = (project: Project): string[] => [
  ...new Set(project.clones.flatMap((c) => /^github\/([^/]+\/[^/]+)$/.exec(c.repository.remote)?.[1] ?? [])),
];

/** GitHub accepts every key that could be tested. An environment that is silent proves nothing. */
export function keysState(keys: CloneKey[]): StepState {
  if (keys.some((k) => k.state === "revoked")) return "todo";
  return keys.some((k) => k.state === "active") && keys.every((k) => k.state !== "unknown") ? "done" : "unknown";
}

/** What applies to the repository. A project that expects nothing of a step does not have it. */
export function stepsOf(
  settings: RepositorySettings | null,
  /** GitHub hides the repository from the app. */
  hidden: boolean,
  keys: CloneKey[],
): { id: RepositoryStep; state: StepState }[] {
  if (!settings && !hidden) return [];
  const steps: { id: RepositoryStep; state: StepState }[] = [
    { id: "access", state: settings?.access && !hidden ? "done" : "todo" },
  ];
  if (keys.length) steps.push({ id: "key", state: keysState(keys) });
  if (settings && !hidden) {
    const { declared, definition, rulesets, rules, default_branch: branch } = settings;
    if (declared || definition === "invalid") {
      const compared = rulesets === "read" && definition === "read";
      steps.push({ id: "rules", state: !compared ? "unknown" : rules.some(needsFix) ? "todo" : "done" });
    }
    if (branch.expected !== null) {
      steps.push({ id: "branch", state: branch.expected === branch.actual ? "done" : "todo" });
    }
  }
  return steps;
}

export interface RepositoryReading {
  /** The last reading; `null`: none was ever made. */
  settings: Ref<RepositorySettings | null>;
  keys: Ref<CloneKey[]>;
  reading: Ref<boolean>;
  /** Why GitHub could not be read this time: `settings` is then what it said before. */
  failure: Ref<(Explained & { code: string | null }) | null>;
  steps: Ref<{ id: RepositoryStep; state: StepState }[]>;
  /** GitHub alone, now. */
  read: () => Promise<void>;
  /** The key of one clone, now. */
  checkKey: (environment: string) => Promise<void>;
  /** GitHub and every key that can be tested. */
  refresh: () => Promise<void>;
}

/**
 * Reads the repository when the page opens, and on request. `changed`: something was read, what
 * needs attention may have changed.
 */
export function useRepository(
  client: DataClient,
  project: () => Project,
  repository: () => string | null,
  changed: () => void,
): RepositoryReading {
  const settings = shallowRef<RepositorySettings | null>(null);
  const failure: RepositoryReading["failure"] = shallowRef(null);
  const reading = ref(false);
  const states = ref<Record<string, KeyState>>({});
  /** Changes with the repository: an answer about the one before is dropped. */
  let turn = 0;

  const keys = computed<CloneKey[]>(() =>
    project().clones.map(({ environment, repository: clone }) => ({
      environment: environment.name,
      project: clone.project,
      state: environment.status === "ok" ? (states.value[environment.name] ?? null) : null,
    })),
  );

  async function read(): Promise<void> {
    const name = repository();
    const mine = turn;
    if (name === null) return;
    try {
      const answer = await client.repositorySettings(name);
      if (mine !== turn) return;
      settings.value = answer;
      failure.value = null;
      changed();
    } catch (error) {
      if (mine !== turn) return;
      failure.value = { ...explain(error), code: error instanceof CommandFailure ? error.code : null };
    }
  }

  async function checkKey(environment: string): Promise<void> {
    const mine = turn;
    const clone = project().clones.find((c) => c.environment.name === environment);
    if (!clone || clone.environment.status !== "ok" || clone.repository.key.fingerprint === null) return;
    // An environment that fails to test it does not say that the key is refused.
    const state = await client.checkKey(environment, clone.repository.project).catch(() => "unknown" as const);
    if (mine === turn) states.value = { ...states.value, [environment]: state };
  }

  async function refresh(): Promise<void> {
    if (reading.value || repository() === null) return;
    const mine = turn;
    reading.value = true;
    await read();
    // Without an answer from GitHub the settings are not judged: nothing to test for them.
    if (mine === turn && (!failure.value || failure.value.code === "no_access")) {
      await Promise.all(project().clones.map((c) => checkKey(c.environment.name)));
    }
    if (mine === turn) reading.value = false;
  }

  async function open(): Promise<void> {
    const mine = ++turn;
    settings.value = null;
    failure.value = null;
    reading.value = false;
    states.value = {};
    const name = repository();
    if (name === null) return;
    // What was read before is there at once, and kept if GitHub does not answer.
    const before = client.knownSettings().then(
      (known) => mine === turn && !settings.value && (settings.value = known[name] ?? null),
      () => undefined,
    );
    await Promise.all([before, refresh()]);
  }

  watch(repository, open);
  onMounted(open);
  onUnmounted(() => turn++);

  const steps = computed(() => {
    const code = failure.value?.code;
    if (failure.value && code !== "no_access") return [];
    return stepsOf(settings.value, code === "no_access", keys.value);
  });
  return { settings, keys, reading, failure, steps, read, checkKey, refresh };
}
