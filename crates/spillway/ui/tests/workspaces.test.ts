import userEvent from "@testing-library/user-event";
import { within } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";

import { fakeClient } from "../src/data/client";
import { webLink } from "../src/url";
import { axeViolations } from "./axe";
import { choose, mount, unmountAll } from "./mount";

afterEach(unmountAll);

async function open(client = fakeClient()) {
  const screen = mount(client, "#/workspaces");
  await screen.findByRole("region", { name: "Restes sans application" });
  await expect.poll(() => screen.queryByText("Chargement…"), { timeout: 20_000 }).toBeNull();
  return screen;
}
const rows = (screen: Awaited<ReturnType<typeof open>>) =>
  within(screen.getByRole("region", { name: "Ateliers" })).getAllByRole("row").slice(1);
const row = (_: unknown, slug: string) =>
  document.querySelector(`th a[href$="%2F${slug}"]`)!.closest("tr") as HTMLElement;

describe("the workspaces screen", () => {
  it("lists every workspace with its environment, worktree and URL", async () => {
    const screen = await open();
    expect(rows(screen)).toHaveLength(6);
    const first = row(screen, "demo-site-fix-login");
    expect(first.textContent).toContain("local");
    // The branch names the workspace, over its project; its path is on its page.
    expect(first.querySelector("th a")?.textContent).toBe("fix/login");
    expect(first.querySelector("th")?.textContent).toContain("demo-site");
    expect(first.textContent).not.toContain("/worktrees/");
    expect(first.textContent).toContain("Opérateur");
    expect(first.textContent).toContain("2 fichiers non commités");
    expect(first.textContent).toContain("1 commit non poussé");
    expect([...first.querySelectorAll('a[target="_blank"]')].map((a) => a.getAttribute("href"))).toEqual([
      "https://github.com/acme/demo-site/tree/fix/login",
      "https://demo-site-fix-login.dev.example.com",
    ]);
    expect(row(screen, "demo-lib-docs-readme").textContent).toContain("Pas d'URL");
    expect(row(screen, "demo-api-feat-tokens").textContent).toMatch(/périmé/i);
    expect(screen.getByText(/aucune donnée reçue : dev-server-3, dev-server-4/)).toBeTruthy();
  });

  it("filters by environment and project, by keyboard or pointer", async () => {
    const user = userEvent.setup();
    const screen = await open();
    await choose(user, screen.getByRole("combobox", { name: "Environnement" }), "dev-server-1");
    expect(rows(screen)).toHaveLength(3);
    await choose(user, screen.getByRole("combobox", { name: "Projet" }), "demo-api");
    expect(rows(screen)).toHaveLength(1);
    expect(screen.getByText("1 atelier")).toBeTruthy();
    await choose(user, screen.getByRole("combobox", { name: "Environnement" }), "local");
    expect(screen.getByText("Aucun atelier ne correspond à ces filtres.")).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Aucun résultat" })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Effacer les filtres" }));
    expect(rows(screen).length).toBeGreaterThan(1);
  });

  it("lists what was left without an application, but never the clone", async () => {
    const screen = await open();
    const left = screen.getByRole("region", { name: "Restes sans application" });
    expect(left.textContent).toContain("spike/cache");
    expect(left.textContent).toContain("demo-old.dev.example.com");
    expect(left.textContent).not.toContain("/demo-site/repo");
    expect(screen.getByText(/ils ne répondent pas : dev-server-2/)).toBeTruthy();
  });

  it("shows the last known worktrees of a silent environment, with when they were read", async () => {
    const screen = mount(fakeClient(), "#/workspaces");
    const left = await screen.findByRole("region", { name: "Tableau des restes" });
    expect(left.textContent).toContain("demo-api-fix-headers");
    expect(left.textContent).toContain("Périmé : lu le");
    const row = (await screen.findByRole("link", { name: "feat/tokens" })).closest("tr")!;
    expect(row.textContent).toContain("3 fichiers non commités");
    expect(row.textContent).toContain("Périmé : lu le");
  });

  it("copies a URL and says so", async () => {
    const user = userEvent.setup();
    const screen = await open();
    const url = "https://demo-site-fix-login.dev.example.com";
    await user.click(screen.getByRole("button", { name: `Copier l'adresse ${url}`, hidden: true }));
    expect(await navigator.clipboard.readText()).toBe(url);
    expect(await screen.findByText(`Copié : ${url}`)).toBeTruthy();
  });

  it("does not link what is not a web address", () => {
    for (const good of ["https://demo.dev.example.com", "http://demo.localhost:8880/a?b=1&c=%20#d"]) {
      expect(webLink(good)).toBe(good);
    }
    // The cases of `is_web_address`, in spillway-ui-commands/src/open.rs.
    for (const bad of [
      "",
      "https://",
      "https:///path",
      "file:///etc/passwd",
      "javascript:alert(1)",
      "data:text/html,x",
      "-https://a",
      "HTTPS://a",
      "https://a b",
      "https://a\n",
      'https://a"',
      "https://a\\b",
      "https://user@example.com",
      "https://github.com@other.example",
      "https://é.example.com",
      `https://${"a".repeat(3000)}`,
    ]) {
      expect(webLink(bad), bad).toBeNull();
    }
  });

  it("has no violation that axe can see without a browser", async () => {
    await open();
    expect(await axeViolations()).toEqual([]);
  });
});

it("says which environments have no slot left, and counts the leftovers", async () => {
  const data = fakeClient();
  const environments = await data.listEnvironments();
  const local = environments[0]!;
  local.info!.limits.max_workspaces = local.workspaces!.length;
  const screen = mount(fakeClient({ environments }), "#/workspaces");
  expect(await screen.findByText(/local : limite atteinte\./)).toBeTruthy();
  expect(await screen.findByText(/\d+ worktrees?, \d+ URLs?/)).toBeTruthy();
});
