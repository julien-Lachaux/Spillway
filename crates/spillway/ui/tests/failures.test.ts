import { readFileSync } from "node:fs";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { fakeClient } from "../src/data/client";
import type { EnvironmentStatus } from "../src/data/types";
import { helpForError } from "../src/documentation/topics";
import { CommandFailure, environmentReason, explain, workspaceReason } from "../src/failure";
import { failureText } from "../src/strings";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

/** What the core says in English of environments and workspaces of the fake data. */
const ENGLISH = /unreachable:|ended with status|host key|speaks contracts|not configured/;

describe("why something failed", () => {
  it("has French words for every code of the contract", () => {
    const source = readFileSync("../../spillway-common/src/envelope.rs", "utf8");
    const listed = source.slice(source.indexOf("error_codes! {\n"));
    const codes = [...listed.slice(0, listed.indexOf("\n}")).matchAll(/=> "([a-z_]+)"/g)].map((m) => m[1]!);
    expect(codes.length).toBeGreaterThan(30);
    expect(codes.filter((code) => !(code in failureText))).toEqual([]);
  });

  it("says what refused the adoption, by the name of the file when there is one", () => {
    const said = (code: string, subject: string | null) => explain(new CommandFailure(code, "", subject)).text;
    expect(said("binary_checksum_mismatch", "/c/spillway-project")).toMatch(/^Le fichier \/c\/spillway-project .*supprimez-le/);
    expect(said("binary_checksum_mismatch", null)).toMatch(/téléchargé .* supprimé sans être lancé/);
    expect(said("path_conflict", "a, b")).toContain(" : a, b. ");
    expect(said("submodule_present", "tools/spillway")).toContain("(tools/spillway)");
    expect(said("io_error", null)).toContain("lire ou écrire un fichier");
    for (const code of ["binary_checksum_mismatch", "path_conflict", "submodule_present", "io_error", "release_signature"])
      expect(helpForError(code)?.page).toBe("guide/troubleshooting");
  });

  it("keeps the words of the core apart, whatever the code", () => {
    expect(explain(new CommandFailure("busy", "another call runs"))).toEqual({
      text: "Une autre opération est en cours. Réessayez quand elle sera finie.",
      detail: "another call runs",
      code: "busy",
      subject: null,
    });
    expect(explain(new CommandFailure("from_later", "new words"))).toEqual({
      text: "L'action a échoué, pour une raison que cette application ne connaît pas.",
      detail: "new words (from_later)",
      code: "from_later",
    });
    expect(workspaceReason("from_later")).toBe("L'atelier signale une erreur.");
    expect(workspaceReason(null)).toBe("L'atelier signale une erreur.");
  });

  it.each(["#/overview", "#/environments", "#/notifications", "#/configuration/limits", "#/projects/demo-site"])(
    "shows no English words of the core on %s",
    async (hash) => {
      const screen = mount(fakeClient(), hash);
      await screen.findByRole("heading", { level: 1 });
      await expect.poll(() => document.querySelector("main")!.textContent!.length).toBeGreaterThan(200);
      // The banners give them apart, as a technical detail.
      document.querySelectorAll("main code").forEach((e) => e.remove());
      expect(document.querySelector("main")!.textContent).not.toMatch(ENGLISH);
    },
  );

  it.each(["#/environments/dev-server-2", "#/environments/dev-server-3", "#/environments/dev-server-4"])(
    "marks the words of the core as English on %s",
    async (hash) => {
      const screen = mount(fakeClient(), hash);
      await screen.findAllByText(/Détail technique/);
      const details = [...document.querySelectorAll("main .detail")].filter((e) => e.textContent!.startsWith("Détail technique"));
      expect(details.length).toBeGreaterThan(0);
      for (const detail of details) expect(detail.querySelector("code")!.lang).toBe("en");
    },
  );

  it("words the state of an environment by its code", () => {
    const why = (status: EnvironmentStatus, code: string | null) => environmentReason({ status, code });
    expect(why("ok", null)).toBe("");
    expect(why("error", "not_configured")).toBe("La machine répond, mais Spillway n'y est pas encore configuré.");
    expect(why("stale", "ssh_key_refused")).toContain("refuse la clé SSH");
    expect(why("stale", "host_key_changed")).toContain("une autre clé que celle confirmée");
    // Not said, or not known here: what the state alone means.
    expect(why("stale", null)).toBe("Pas de réponse, ou connexion refusée.");
    expect(why("error", "from_later")).toBe("La machine répond, mais refuse de donner son état.");
    expect(why("incompatible", "incompatible_contract")).toContain("ne se comprennent pas");
  });

  it("does not ask to switch on a machine that answered", async () => {
    const client = fakeClient();
    const found = await client.listEnvironments();
    client.listEnvironments = async () =>
      found.map((e) => (e.name === "dev-server-1" ? { ...e, status: "stale" as const, code: "ssh_key_refused", reason: "x" } : e));
    const screen = mount(client, "#/environments/dev-server-1");
    const title = await screen.findByText(/dev-server-1 est injoignable/);
    const banner = title.closest(".banner")!;
    expect(banner.textContent).toContain("refuse la clé SSH");
    expect(banner.textContent).not.toContain("est allumé");
    expect(await axeViolations()).toEqual([]);
  });

  it("announces the French sentence and leaves the detail beside it", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    client.checkEnvironment = () => Promise.reject(new CommandFailure("unreachable", "ended with status 255"));
    const screen = mount(client, "#/environments/dev-server-1");
    await user.click(await screen.findByRole("button", { name: "Vérifier la connexion" }));
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("La machine ne répond pas");
    expect(alert.textContent).not.toContain("status 255");
    expect(screen.getByText("ended with status 255")).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
  });
});
