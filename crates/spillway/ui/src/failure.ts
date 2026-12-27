// Why a command failed, in words the operator can act on.
import type { EnvironmentStatus } from "./data/types";
import { environmentText, failureText, statusReason, text } from "./strings";

/** A refusal of the core: `specs/spec-ui-data.md` lists the codes. */
export class CommandFailure extends Error {
  constructor(
    readonly code: string,
    /** What the core says of it, in English. */
    readonly detail = "",
    /** What to act on: a program, an account, a repository. */
    readonly subject: string | null = null,
  ) {
    super(detail ? `${detail} (${code})` : code);
  }
}

export interface Explained {
  text: string;
  /** The words of the core, for a report: not translated. */
  detail: string | null;
  /** What the documentation is searched by; none for a sentence of the view. */
  code?: string | null;
  /** What it is about, as the core names it: a file, a repository. */
  subject?: string | null;
}

export function explain(error: unknown): Explained {
  if (error instanceof CommandFailure) {
    const known = failureText[error.code];
    if (known) return { text: known(error.subject), detail: error.detail || null, code: error.code, subject: error.subject };
    return { text: text.failedUnknown, detail: error.message, code: error.code };
  }
  return { text: text.actionFailed(error instanceof Error ? error.message : String(error)), detail: null };
}

/** Why an environment cannot be used now, without the words of the core. */
export function environmentReason({ status, code }: { status: EnvironmentStatus; code?: string | null }): string {
  if (status === "ok") return "";
  const known = code && (status === "stale" || status === "error") ? environmentText[code] ?? failureText[code]?.(null) : null;
  return known ?? statusReason[status];
}

/** Why a workspace failed, by the code of the contract. */
export function workspaceReason(code: string | null): string {
  return (code !== null && failureText[code]?.(null)) || text.workspaceError;
}
