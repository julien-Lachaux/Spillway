// What the view receives. `EnvironmentInfo` and `Workspace` mirror the contract types of
// `spillway-common` (`environment.info`, `workspace.list`), with the same JSON names;
// `EnvironmentSnapshot` follows what `spillway env ls` reports for each environment.

export type Role = "dev" | "runner" | "orchestrator" | "sensei";

export interface EnvironmentInfo {
  name: string;
  kind: "local" | "remote";
  roles: Role[] | null;
  runner: string | null;
  os: string | null;
  engine: string | null;
  version: string;
  domain: string;
  url_scheme: string;
  limits: {
    max_workspaces: number;
    ceiling: number | null;
    max_runs: number | null;
    runs_ceiling: number | null;
    editable: boolean;
  };
  usage: { workspaces: number | null };
  auto_update: "off" | "patch" | "minor" | null;
  update: {
    version: string;
    state: "pending" | "waiting" | "done" | "refused" | "failed";
    message: string | null;
  } | null;
  operator_set: boolean;
  warnings: { code: string; message: string }[];
}

export type WorkspaceState = "starting" | "running" | "stopped" | "failed" | "removing";

export interface Workspace {
  slug: string;
  project: string;
  branch: string;
  worktree: string;
  /** `null`: the project declares no `workspace.up`. */
  url: string | null;
  state: WorkspaceState;
  error: { code: string; message: string } | null;
  containers: { running: number; total: number };
  warnings: {
    code: string;
    container: string;
    criterion: number;
    resource: string;
    value: number;
    limit: number;
  }[];
  created_at: string;
  created_by: string;
}

/**
 * `stale`: unreachable, what is shown is the last known data, if any.
 * `incompatible`: no contract in common; blocking.
 * `unconfirmed`: listed by address only, without a confirmed host key.
 */
export type EnvironmentStatus = "ok" | "stale" | "incompatible" | "error" | "unconfirmed";

export interface EnvironmentSnapshot {
  /** `null` only when `unconfirmed`. */
  name: string | null;
  /** `null` for the local environment. */
  address: string | null;
  status: EnvironmentStatus;
  /** Why the status is not `ok`. */
  reason: string | null;
  version: string | null;
  /** UTC, RFC 3339. */
  last_contact: string | null;
  info: EnvironmentInfo | null;
  /** `null`: never read. */
  workspaces: Workspace[] | null;
}
