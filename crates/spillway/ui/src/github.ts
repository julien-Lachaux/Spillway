// What GitHub says of the branches of the workspaces, given by the app to the screens that show
// them, and the pages of GitHub. A name comes from a repository: each part of an address is encoded.
import { inject, type InjectionKey, type Ref } from "vue";

import type { EnvironmentSnapshot, OnGithub, Task } from "./data/types";
import { webLink } from "./url";

const NAME = /^[A-Za-z0-9_][A-Za-z0-9._-]*$/;

/** `owner/name` of a `github/owner/name` remote; `null` for another forge. */
export function onGithub(remote: string | null | undefined): string | null {
  const [forge, owner, name, ...rest] = remote?.split("/") ?? [];
  return forge === "github" && !rest.length && NAME.test(owner ?? "") && NAME.test(name ?? "") ? `${owner}/${name}` : null;
}

/** `encodeURIComponent` leaves `'`, which no address may have here. The `/` of a branch stay. */
const path = (branch: string) =>
  branch.split("/").map((part) => encodeURIComponent(part).replace(/'/g, "%27")).join("/");

export const comparePage = (repository: string, base: string, branch: string) =>
  webLink(`https://github.com/${repository}/compare/${path(base)}...${path(branch)}?expand=1`);
export const pullRequestPage = (repository: string, number: number) =>
  webLink(`https://github.com/${repository}/pull/${number}`);
export const branchPage = (repository: string, branch: string) =>
  webLink(`https://github.com/${repository}/tree/${path(branch)}`);

export interface Github {
  environments: EnvironmentSnapshot[];
  /** By `<environment>/<slug>`; `null`: GitHub did not answer, or is not linked. */
  workspaces: Record<string, OnGithub> | null;
}
export const githubKey: InjectionKey<Ref<Github>> = Symbol("github");

export function useGithub() {
  const all = inject(githubKey, undefined);
  const repository = (environment: string | null, project: string) =>
    onGithub(
      all?.value.environments
        .find((e) => e.name === environment)
        // A task names its project without its group.
        ?.repositories?.find((r) => r.project === project || r.project.split("/").pop() === project)?.remote,
    );
  const workspace = (environment: string | null, slug: string | null) =>
    all?.value.workspaces?.[`${environment}/${slug}`] ?? null;
  /** What `BranchLink` needs, for the branch of a workspace. */
  const branch = (environment: string | null, project: string, slug: string | null) => {
    const found = workspace(environment, slug);
    return {
      repository: repository(environment, project),
      there: found?.branch ?? null,
      gone: found?.pull_request?.state === "merged",
    };
  };
  return {
    repository,
    workspace,
    branch,
    /** A task sends its branch with its pull request, and its workspace may be gone since. */
    taskBranch: (environment: string | null, task: Task) => {
      const known = branch(environment, task.project, task.workspace);
      if (known.there !== null) return known;
      if (!task.pull_request) return { ...known, there: false };
      return task.pull_request.state === "open" ? known : { ...known, repository: null };
    },
  };
}
