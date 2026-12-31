import userEvent from "@testing-library/user-event";
import { screen as page, within } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";

import { fakeClient } from "../src/data/client";
import { webLink } from "../src/url";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

async function open(hash: string, client = fakeClient()) {
  const screen = mount(client, hash);
  await screen.findByRole("heading", { level: 1 });
  await expect.poll(() => screen.queryByText("Chargement…"), { timeout: 20_000 }).toBeNull();
  return screen;
}
const row = (slug: string) => document.querySelector(`th a[href$="%2F${slug}"]`)!.closest("tr") as HTMLElement;

describe("the old addresses of the list of the workspaces", () => {
  it.each(["#/workspaces", "#/workspaces/", "#/workspaces/new"])("%s leads to the projects", async (hash) => {
    const screen = mount(fakeClient(), hash);
    expect(await screen.findByRole("heading", { level: 1, name: "Projets" })).toBeTruthy();
    expect(page.queryByRole("dialog")).toBeNull();
    const current = document.querySelector("#sidebar [aria-current=page]")!;
    expect(current.textContent).toContain("Projets");
  });

  it("are in neither the sidebar nor the palette, where each workspace stays", async () => {
    const user = userEvent.setup();
    const screen = await open("#/overview");
    expect(within(screen.getByRole("navigation", { name: "Sections" })).queryByRole("link", { name: /^Ateliers/ })).toBeNull();
    await user.keyboard("{Control>}k{/Control}");
    await user.type(await page.findByRole("combobox"), "atelier");
    const found = page.getAllByRole("option").map((o) => o.textContent);
    expect(found.some((o) => o!.includes("demo-site-fix-login"))).toBe(true);
    // The page of the documentation.
    expect(found.filter((o) => /^(Nouvel atelier|Ateliers)/.test(o!))).toEqual(["Ateliers"]);
  });
});

describe("the page of a workspace", () => {
  it("belongs to its project, which its breadcrumb leads to", async () => {
    const screen = await open("#/workspaces/local%2Fdemo-site-fix-login");
    const crumbs = within(screen.getByRole("navigation", { name: "Fil d'Ariane" }));
    expect(crumbs.getByRole("link", { name: "demo-site" }).getAttribute("href")).toBe("#/projects/demo-site");
    expect(document.querySelector("#sidebar [aria-current=page]")!.textContent).toContain("Projets");
  });

  it("belongs to the projects when it is not known", async () => {
    const screen = await open("#/workspaces/local%2Fnowhere");
    const crumbs = within(screen.getByRole("navigation", { name: "Fil d'Ariane" }));
    expect(crumbs.getByRole("link", { name: "Projets" }).getAttribute("href")).toBe("#/projects");
  });
});

describe("the workspaces of a project and of an environment", () => {
  it("are listed on the project, with their environment", async () => {
    await open("#/projects/demo-site");
    expect(row("demo-site-fix-login").textContent).toContain("local");
    expect(row("demo-site-feat-search").textContent).toContain("dev-server-1");
    expect(document.querySelector('th a[href$="demo-lib-docs-readme"]')).toBeNull();
  });

  it("are listed on the environment, with their worktree and their URL", async () => {
    await open("#/environments/local");
    const first = row("demo-site-fix-login");
    // The branch names the workspace, over its project; its path is on its page.
    expect(first.querySelector("th a")?.textContent).toBe("fix/login");
    expect(first.querySelector("th")?.textContent).toContain("demo-site");
    expect(first.textContent).not.toContain("/worktrees/");
    expect(first.textContent).toContain("Opérateur");
    await expect.poll(() => row("demo-site-fix-login").textContent).toContain("2 fichiers non commités");
    expect(first.textContent).toContain("1 commit non poussé");
    expect([...first.querySelectorAll('a[target="_blank"]')].map((a) => a.getAttribute("href"))).toEqual([
      "https://github.com/acme/demo-site/tree/fix/login",
      "https://demo-site-fix-login.dev.example.com",
    ]);
    expect(row("demo-lib-docs-readme").textContent).toContain("Pas d'URL");
  });

  it("come with what was left without an application, but never the clone", async () => {
    const screen = await open("#/environments/dev-server-1");
    const left = await screen.findByRole("region", { name: "Restes sans application" });
    expect(left.textContent).toContain("1 worktree, 1 URL");
    expect(left.textContent).toContain("spike/cache");
    expect(left.textContent).toContain("demo-old.dev.example.com");
    expect(left.textContent).not.toContain("/demo-site/repo");
  });

  it("are the last known ones on a silent environment, with when they were read", async () => {
    const screen = await open("#/environments/dev-server-2");
    const left = await screen.findByRole("region", { name: "Restes sans application" });
    expect(left.textContent).toContain("ils ne répondent pas : dev-server-2");
    expect(left.textContent).toContain("demo-api-fix-headers");
    expect(left.textContent).toContain("Périmé : lu le");
    expect(row("demo-api-feat-tokens").textContent).toContain("3 fichiers non commités");
    expect(row("demo-api-feat-tokens").textContent).toContain("Périmé : lu le");
  });

  it("name the environments that never answered, rather than look complete", async () => {
    let screen = await open("#/projects/demo-site");
    expect(screen.getByText("Ateliers inconnus, aucune donnée reçue : dev-server-3, dev-server-4.")).toBeTruthy();
    unmountAll();
    const environments = structuredClone(await fakeClient().listEnvironments());
    for (const environment of environments) if (environment.workspaces) environment.workspaces = [];
    screen = await open("#/projects/demo-site", fakeClient({ environments }));
    expect(screen.getByText(/^Ateliers inconnus/)).toBeTruthy();
    expect(screen.queryByText("Aucun atelier")).toBeNull();
  });

  it("say that what was left could not be looked for", async () => {
    const client = { ...fakeClient(), listRoutes: () => Promise.reject(new Error("unreachable")) };
    const screen = await open("#/environments/local", client);
    expect(await screen.findByText(/^Restes sans application non vérifiés/)).toBeTruthy();
  });

  it("copies a URL and says so", async () => {
    const user = userEvent.setup();
    const screen = await open("#/projects/demo-site");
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
});
