import { afterEach, expect, test, vi } from "vitest";

import { tauriClient } from "../src/data/tauri";
import { explain } from "../src/failure";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

test("each method invokes its command with the names of the contract", async () => {
  const invoke = vi.fn(async () => undefined);
  const client = tauriClient(invoke);

  await client.listEnvironments();
  await client.workspaceDown("dev-1", "a-slug");
  await client.workspaceDownMerged("dev-1", "a-slug");
  await client.approveTask("local", "t1");
  await client.approveTask("dev-1", "t1", { repository: "acme/demo", passphrase: "x" });
  await client.markRead(["x"]);
  await client.markRead(["x"], false);
  await client.notices();
  await client.desktop();
  await client.testNotification();
  await client.history("dev-1", "from", "to", 60);
  await client.saveConfiguration({ shortcuts_enabled: false });

  expect(invoke.mock.calls).toEqual([
    ["list_environments", {}],
    ["workspace_down", { environment: "dev-1", slug: "a-slug" }],
    ["workspace_down_merged", { environment: "dev-1", slug: "a-slug" }],
    ["task_approve", { orchestrator: "local", task: "t1" }],
    ["task_approve", { orchestrator: "dev-1", task: "t1", repository: "acme/demo", passphrase: "x" }],
    ["mark_read", { ids: ["x"], read: true }],
    ["mark_read", { ids: ["x"], read: false }],
    ["notices", {}],
    ["desktop", {}],
    ["notification_test", {}],
    ["history", { environment: "dev-1", from: "from", to: "to", step: 60 }],
    ["save_configuration", { shortcuts_enabled: false }],
  ]);
});

test("the rules invoke their commands", async () => {
  const invoke = vi.fn(async () => undefined);
  const client = tauriClient(invoke);
  await client.rules();
  await client.ruleRuns("dev-1", "demo", "nightly");
  await client.enableRule("dev-1", "demo", "nightly", "box", true);
  await client.projectAgents("dev-1", "demo");
  const rule = { orchestrator: "dev-1", project: "demo", rule: "nightly" };
  expect(invoke.mock.calls).toEqual([
    ["rules", {}],
    ["rule_runs", rule],
    ["rule_enable", { ...rule, environment: "box", enabled: true }],
    ["project_agents", { environment: "dev-1", project: "demo" }],
  ]);
});

test("the agents invoke their commands, and give the pull request alone", async () => {
  const invoke = vi.fn(async () => ({ pull_request: null }));
  const client = tauriClient(invoke);
  await client.agentSettings("acme/demo");
  expect(await client.changeAgents("acme/demo", { fixer: false })).toBeNull();
  await client.agentTexts("acme/demo", "fixer");
  expect(await client.changeAgentText("acme/demo", "fixer", "- Old.", null)).toBeNull();
  const repository = "acme/demo";
  expect(invoke.mock.calls).toEqual([
    ["agent_choices", { repository }],
    ["agent_choices_change", { repository, active: { fixer: false } }],
    ["agent_text", { repository, agent: "fixer" }],
    ["agent_text_change", { repository, agent: "fixer", read: "- Old.", content: null }],
  ]);
});

test("the providers invoke their commands", async () => {
  const invoke = vi.fn(async () => undefined);
  const client = tauriClient(invoke);
  const wanted = { provider: "a", command: ["a"], test: null, models: {}, quota: null, note: null, container: null, domains: [] };
  await client.providerSettings("local", ["a"]);
  await client.saveProvider("local", wanted, false);
  await client.saveProviderKey("local", "a", "made up");
  await client.removeProvider("local", "a");
  expect(invoke.mock.calls).toEqual([
    ["provider_settings", { environment: "local", look_for: ["a"] }],
    ["provider_save", { environment: "local", wanted, write: false }],
    ["provider_key", { environment: "local", provider: "a", key: "made up" }],
    ["provider_remove", { environment: "local", provider: "a" }],
  ]);
});

test("the trusted repositories invoke their commands", async () => {
  const invoke = vi.fn(async () => undefined);
  const client = tauriClient(invoke);
  await client.trustedRepositories("dev-1");
  await client.changeTrust("dev-1", "github.com/acme/demo", true, "made up");
  const change = { environment: "dev-1", repository: "github.com/acme/demo", trusted: true, passphrase: "made up" };
  expect(invoke.mock.calls).toEqual([
    ["trusted_repositories", { environment: "dev-1" }],
    ["trust_change", change],
  ]);
});

test("setting up invokes its commands, and reads the account alone", async () => {
  const invoke = vi.fn(async () => ({ login: "octo" }));
  const client = tauriClient(invoke);

  await client.probeEnvironment("dev-1", "a@b");
  await client.addEnvironment("dev-1", "a@b", "SHA256:x");
  await client.requestRoles("dev-1", ["dev"]);
  expect(await client.githubStatus()).toBe("octo");
  await client.githubApp();
  await client.checkGithubApp("Iv1.abc");
  await client.githubAccess();
  await client.openDocumentation("fr", "guide/start", null);
  await client.startGithubLink();
  expect(await client.pollGithubLink()).toBe("octo");
  await client.createProject({ environment: "local", name: "demo", public: false });
  await client.deployProject("local", "acme/demo");
  await client.stepDeployment("local", "acme/demo");
  await client.assignProject("local", "acme/demo");
  await client.abandonDeployment("local", "acme/demo");
  await client.briefs();
  await client.startBrief("acme/demo", "local", true);
  await client.openBrief("acme/demo");
  const content = { step: 1, copied: false, idea: "An app.", answer: "", decisions: {} };
  await client.saveBrief("acme/demo", content);
  await client.dropBrief("acme/demo");
  await client.proposeBrief("acme/demo");
  await client.projectDefinition("acme/demo");
  await client.githubRepositories(2);
  await client.githubOwners();
  await client.openGithubPage("deploy-key", "acme/demo");
  await client.openGithubPage("ssh-key");
  await client.trustGithub();
  await client.workstationKey();
  await client.createWorkstationKey("a passphrase");
  await client.openWorkstationKey("a passphrase");
  await client.recoverWorkstationKey();
  await client.checkProject("git", "local", { name: "demo", owner: "acme" });
  await client.checkProject("tools", "local", { repository: "acme/demo" });
  await client.installProjectTool();
  await client.unlinkGithub();

  expect(invoke.mock.calls).toEqual([
    ["environment_probe", { name: "dev-1", address: "a@b" }],
    ["environment_add", { name: "dev-1", address: "a@b", fingerprint: "SHA256:x" }],
    ["environment_roles", { environment: "dev-1", roles: ["dev"] }],
    ["github_status", {}],
    ["github_app", {}],
    ["github_app_check", { client_id: "Iv1.abc" }],
    ["github_access", {}],
    ["documentation_open", { language: "fr", page: "guide/start", part: null }],
    ["github_link_start", {}],
    ["github_link_poll", {}],
    ["project_create", { environment: "local", name: "demo", public: false }],
    ["project_deploy", { environment: "local", repository: "acme/demo" }],
    ["project_step", { environment: "local", repository: "acme/demo" }],
    ["project_assign", { environment: "local", repository: "acme/demo" }],
    ["project_abandon", { environment: "local", repository: "acme/demo" }],
    ["briefs", {}],
    ["brief_start", { repository: "acme/demo", environment: "local", public: true }],
    ["brief_open", { repository: "acme/demo" }],
    ["brief_save", { repository: "acme/demo", content }],
    ["brief_drop", { repository: "acme/demo" }],
    ["brief_propose", { repository: "acme/demo" }],
    ["project_definition", { repository: "acme/demo" }],
    ["github_repositories", { page: 2 }],
    ["github_owners", {}],
    ["github_page", { page: "deploy-key", repository: "acme/demo" }],
    ["github_page", { page: "ssh-key" }],
    ["github_trust", {}],
    ["workstation_key", {}],
    ["workstation_key_create", { passphrase: "a passphrase" }],
    ["workstation_key_open", { passphrase: "a passphrase" }],
    ["workstation_key_recover", { passphrase: undefined }],
    ["project_check", { check: "git", environment: "local", name: "demo", owner: "acme" }],
    ["project_check", { check: "tools", environment: "local", repository: "acme/demo" }],
    ["project_tool_install", {}],
    ["github_unlink", {}],
  ]);
});

test("the required reviews invoke their commands", async () => {
  const invoke = vi.fn(async () => undefined);
  const client = tauriClient(invoke);
  await client.requiredReviews("acme/demo");
  await client.changeReviews("acme/demo", "Code review", "Security review");
  expect(invoke.mock.calls).toEqual([
    ["github_reviews", { repository: "acme/demo" }],
    ["github_reviews_change", { repository: "acme/demo", code: "Code review", security: "Security review" }],
  ]);
});

test("a refusal of the core is an error with its message and code", async () => {
  const refused = tauriClient(async () => {
    throw { code: "worktree_dirty", message: "uncommitted changes" };
  });
  await expect(refused.workspaceDown("dev-1", "a")).rejects.toThrow(
    "uncommitted changes (worktree_dirty)",
  );
  const missing = tauriClient(async () => {
    throw { code: "program_missing", message: "x is not there", subject: "x" };
  });
  const error = await missing.installProjectTool().catch((e: unknown) => e);
  expect(explain(error)).toEqual({ text: "Il manque x sur ce poste.", detail: "x is not there", code: "program_missing", subject: "x" });
  expect(explain(new Error("boom"))).toEqual({ text: "L'action a échoué : boom", detail: null });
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
