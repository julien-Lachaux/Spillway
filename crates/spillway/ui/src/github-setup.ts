// Where the setup of the GitHub account stands: four steps, each known by asking, so that it is
// taken up again where it stopped.
import { computed, ref, type Ref } from "vue";

import type { DataClient } from "./data/client";
import type { GithubAccess, GithubApp, GithubPage } from "./data/types";
import { explain, type Explained } from "./failure";

export const setupSteps = ["app", "client", "link", "install"] as const;
export type SetupStep = (typeof setupSteps)[number];

/** Why no installation is good enough. `missing` holds permissions, in the words of GitHub's API. */
export type InstallProblem =
  | { kind: "absent" }
  | { kind: "suspended"; account: string }
  | { kind: "missing"; account: string; missing: string[] };

/** What the first good installation gives, else what is wrong with the first of them. */
export function judge(access: GithubAccess[]): InstallProblem | null {
  const problems = access.map((one): InstallProblem | null => {
    if (one.suspended) return { kind: "suspended", account: one.account };
    // `null`: GitHub does not say, which is no refusal.
    const missing = one.creates === false ? [...one.missing, "repository_creation"] : one.missing;
    return missing.length ? { kind: "missing", account: one.account, missing } : null;
  });
  return problems.length ? (problems.includes(null) ? null : problems[0]!) : { kind: "absent" };
}

/** The page of GitHub where a problem is solved. */
export const pageOf = (problem: InstallProblem): GithubPage =>
  ({ absent: "apps", suspended: "installations", missing: "permissions" } as const)[problem.kind];

export interface GithubSetupState {
  /** `undefined`: not known yet. */
  app: Ref<GithubApp | null | undefined>;
  login: Ref<string | null | undefined>;
  access: Ref<GithubAccess[]>;
  failure: Ref<Explained | null>;
  /** Why GitHub did not answer for the link itself; `null` when it did, or when there is none. */
  linkFailure: Ref<Explained | null>;
  /** When GitHub last answered for the link. */
  checkedAt: Ref<string | null>;
  done: Ref<SetupStep[]>;
  refresh: () => Promise<void>;
}

export function useGithubSetup(client: DataClient): GithubSetupState {
  const app: GithubSetupState["app"] = ref(undefined);
  const login: GithubSetupState["login"] = ref(undefined);
  const access = ref<GithubAccess[]>([]);
  const failure = ref<Explained | null>(null);
  const linkFailure = ref<Explained | null>(null);
  const checkedAt = ref<string | null>(null);

  async function refresh(): Promise<void> {
    const said: Explained[] = [];
    async function ask<T>(question: Promise<T>, without: T): Promise<T> {
      try {
        return await question;
      } catch (error) {
        said.push(explain(error));
        return without;
      }
    }
    // The app first: it is read on this computer.
    app.value = await ask(client.githubApp(), null);
    const before = said.length;
    const account = await ask(client.githubStatus(), null);
    const refused = said[before] ?? null;
    const answered = account === null ? null : new Date().toISOString();
    access.value = account === null ? [] : await ask(client.githubAccess(), []);
    login.value = account;
    linkFailure.value = refused;
    if (answered) checkedAt.value = answered;
    failure.value = said[0] ?? null;
  }

  const done = computed(() => {
    const known = !!app.value?.client_id;
    const linked = known && !!login.value;
    const good = { app: known, client: known, link: linked, install: linked && judge(access.value) === null };
    return setupSteps.filter((step) => good[step]);
  });
  return { app, login, access, failure, linkFailure, checkedAt, done, refresh };
}
