// Why a command failed, in words the operator can act on.
import { failureText, text } from "./strings";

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
}

export function explain(error: unknown): Explained {
  if (error instanceof CommandFailure) {
    const known = failureText[error.code];
    if (known) return { text: known(error.subject), detail: error.detail || null };
  }
  return { text: text.actionFailed(error instanceof Error ? error.message : String(error)), detail: null };
}
