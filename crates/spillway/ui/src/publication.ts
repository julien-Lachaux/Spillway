// Where the publication of a task stands, and what the operator can do once it stopped.
import type { EnvironmentSnapshot, Publication, PublicationStep, Task, TaskState, TrackedTask } from "./data/types";
import { executionEnvironment, phaseOf } from "./model";
import { failureText, publishText, taskState } from "./strings";

export const STEPS: PublicationStep[] = ["fetch", "verify", "push", "pull_request"];

/** The word of a task and the look it borrows from a state: the glyph says it without the colour. */
export function taskBadge(task: Task): { label: string; look: TaskState } {
  const phase = phaseOf(task);
  if (phase === null) return { label: taskState[task.state], look: task.state };
  return { label: publishText.badge[phase], look: phase === "open" ? "running" : "review" };
}

const NAME = /^[A-Za-z0-9_][A-Za-z0-9._-]*$/;

/** The page of the pull request, from the remote of the clone the work was done in. */
export function pullRequestUrl(tracked: TrackedTask, environments: EnvironmentSnapshot[]): string | null {
  const number = tracked.task.pull_request?.number;
  const on = executionEnvironment(tracked);
  const remote = environments
    .find((e) => e.name === on)
    ?.repositories?.find((r) => r.project.split("/").pop() === tracked.task.project)?.remote;
  const [forge, owner, name, ...rest] = remote?.split("/") ?? [];
  if (number === undefined || forge !== "github" || rest.length || !NAME.test(owner ?? "") || !NAME.test(name ?? "")) {
    return null;
  }
  return `https://github.com/${owner}/${name}/pull/${number}`;
}

export interface Stop {
  text: string;
  /**
   * What to do next: the work is reviewed again, the summary is read again, the key of this
   * workstation is opened, or the same is tried again.
   */
  next: "review" | "recap" | "key" | "retry";
  /** What a program said, under this name. */
  output: { label: string; lines: string[] } | null;
}

export function explainStop({ step, failure }: Publication): Stop | null {
  if (!failure) return null;
  const { code, subject, output } = failure;
  const told = (label: string) => (output.length ? { label, lines: output } : null);
  if (code === "publication_moved") return { text: publishText.moved, next: "review", output: null };
  if (code === "publication_outdated") return { text: publishText.outdated, next: "recap", output: null };
  if (code === "publication_check_failed") {
    return { text: publishText.checkFailed, next: "review", output: told(publishText.checkOutput) };
  }
  if (code === "publication_not_recorded") {
    return { text: publishText.notRecorded(subject), next: "retry", output: told(publishText.output) };
  }
  // Only the last step comes after something was sent.
  const sent = step === "pull_request";
  const reason =
    {
      github_unreachable: publishText.unreachable,
      github_forbidden: publishText.forbidden,
      publication_check_unavailable: publishText.checkUnavailable,
      publication_push_refused: publishText.pushRefused,
      publication_fetch_failed: publishText.fetchFailed,
      pull_request_refused: publishText.pullRequestRefused,
    }[code] ??
    failureText[code]?.(subject) ??
    publishText.unknown;
  return {
    text: `${reason} ${sent ? publishText.branchSent : publishText.nothingSent}`,
    next: code === "git_key_locked" ? "key" : "retry",
    output: code === "git_key_locked" || code === "github_unreachable" ? null : told(publishText.output),
  };
}
