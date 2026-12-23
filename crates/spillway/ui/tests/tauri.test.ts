import { afterEach, expect, test, vi } from "vitest";

import { tauriClient } from "../src/data/tauri";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

test("each method invokes its command with the names of the contract", async () => {
  const invoke = vi.fn(async () => undefined);
  const client = tauriClient(invoke);

  await client.listEnvironments();
  await client.workspaceDown("dev-1", "a-slug");
  await client.approveTask("dev-1", "t1");
  await client.markRead(["x"]);
  await client.history("dev-1", "from", "to", 60);
  await client.saveConfiguration({ shortcuts_enabled: false });

  expect(invoke.mock.calls).toEqual([
    ["list_environments", {}],
    ["workspace_down", { environment: "dev-1", slug: "a-slug" }],
    ["task_approve", { orchestrator: "dev-1", task: "t1" }],
    ["mark_read", { ids: ["x"] }],
    ["history", { environment: "dev-1", from: "from", to: "to", step: 60 }],
    ["save_configuration", { shortcuts_enabled: false }],
  ]);
});

test("a refusal of the core is an error with its message and code", async () => {
  const refused = tauriClient(async () => {
    throw { code: "worktree_dirty", message: "uncommitted changes" };
  });
  await expect(refused.workspaceDown("dev-1", "a")).rejects.toThrow(
    "uncommitted changes (worktree_dirty)",
  );
  const broken = tauriClient(async () => {
    throw "no such command";
  });
  await expect(broken.attention()).rejects.toThrow("no such command");
});

test("the view says it cannot load when the core fails", async () => {
  const view = mount(
    tauriClient(async () => {
      throw { code: "local_data", message: "damaged" };
    }),
  );
  expect(await view.findByRole("alert")).toBeTruthy();
});
