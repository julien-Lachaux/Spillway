import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createApp, h, nextTick } from "vue";

import FailureNote from "../src/components/FailureNote.vue";
import { fakeClient } from "../src/data/client";
import DocumentationText from "../src/documentation/DocumentationText";
import { helpKey } from "../src/documentation/help";
import { inline, parse, slug, type Block, type Inline } from "../src/documentation/markdown";
import {
  choose,
  documentation,
  follow,
  headingsOf,
  languages,
  pageOf,
  pagesOf,
  place,
  search,
  translate,
} from "../src/documentation/pages";
import { helpFor, helpForError, repositoryTopic, setupTopic, topicOf } from "../src/documentation/topics";
import { CommandFailure, explain } from "../src/failure";
import { followed, places, screens, type Route } from "../src/route";
import { failureText } from "../src/strings";
import { webLink } from "../src/url";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

beforeEach(() => history.replaceState(null, "", "#/nowhere"));
afterEach(() => {
  unmountAll();
  choose("fr");
  vi.restoreAllMocks();
});

const contents = (block: Block): Inline[][] =>
  block.kind === "code"
    ? []
    : block.kind === "list"
      ? block.items
      : block.kind === "table"
        ? [...block.head, ...block.rows.flat()]
        : [block.content];
const flat = (content: Inline[]): Inline[] =>
  content.flatMap((i) => ("content" in i ? [i, ...flat(i.content)] : [i]));
const embedded = languages.flatMap((language) =>
  pagesOf(language)
    .filter((p) => p.blocks !== null)
    .map((p) => [language, p.name, p] as const),
);

describe("the Markdown read", () => {
  it("reads each block the pages use", () => {
    const blocks = parse(
      "# Title\n\nOne\ntwo `a|b`.\n\n1. first\n   goes on\n2. **second**\n\n- a\n- b\n\n| A | B |\n| --- | --- |\n| `x` | y |\n\n```bash\nrun # it\n\n- kept\n```\n<!-- translates: 0 -->\n",
    );
    expect(blocks.map((b) => b.kind)).toEqual(["heading", "paragraph", "list", "list", "table", "code"]);
    expect(blocks[1]).toMatchObject({ content: [{ text: "One two " }, { kind: "code", text: "a|b" }, { text: "." }] });
    expect(blocks[2]).toMatchObject({ start: 1, items: [[{ text: "first goes on" }], [{ kind: "strong" }]] });
    expect(blocks[4]).toMatchObject({ head: [[{ text: "A" }], [{ text: "B" }]], rows: [[[{ text: "x" }], [{ text: "y" }]]] });
    expect(blocks[5]).toEqual({ kind: "code", text: "run # it\n\n- kept" });
  });

  it("goes on with a list cut by the code of an item", () => {
    expect(parse("1. a\n   ```bash\n   run\n     more\n   ```\n2. b")).toMatchObject([
      { kind: "list", start: 1 },
      { kind: "code", text: "run\n  more" },
      { kind: "list", start: 2 },
    ]);
  });

  it("keeps markup inside a link, and HTML as plain text", () => {
    expect(inline("see [`a` b](c.md#d)")[1]).toEqual({
      kind: "link",
      to: "c.md#d",
      content: [{ kind: "code", text: "a" }, { kind: "text", text: " b" }],
    });
    expect(inline("<img src=x onerror=alert(1)>")).toEqual([{ kind: "text", text: "<img src=x onerror=alert(1)>" }]);
  });

  it("names headings as mdBook does", () => {
    expect(slug("Donner accès à l'app")).toBe("donner-accès-à-lapp");
    expect(slug("What to do, in order")).toBe("what-to-do-in-order");
  });
});

describe("the pages of docs/", () => {
  it("hold the same parts and pages in both languages, the guide and the glossary offline", () => {
    const names = (language: "fr" | "en") => documentation[language].map((p) => p.pages.map((q) => q.name));
    expect(names("fr")).toEqual(names("en"));
    expect(new Set(embedded.map(([, name]) => name))).toEqual(
      new Set([...pagesOf("en").map((p) => p.name).filter((n) => n.startsWith("guide/")), "glossary"]),
    );
    expect(embedded.length).toBeGreaterThan(10);
  });

  it.each(embedded)("%s %s uses only what is read here", (_, name, shown) => {
    const all = shown.blocks!.flatMap(contents).flatMap(flat);
    for (const one of all) {
      if (one.kind === "text") expect(one.text).not.toMatch(/\*\*|`|\]\(|^#+ |<\w|!\[/);
      if (one.kind !== "link") continue;
      const to = follow(name, one.to);
      // A file of the repository: its words stay, without a link.
      if (one.to.startsWith("../../")) expect(to).toBeNull();
      // Another site: it opens in the browser.
      else if (to === null) expect(webLink(one.to), one.to).not.toBeNull();
      else expect(to, one.to).not.toBeNull();
    }
    const ids = headingsOf(shown).map((h) => h.id);
    expect(new Set(ids).size).toBe(ids.length);
    for (const block of shown.blocks!) {
      if (block.kind === "table") for (const row of block.rows) expect(row).toHaveLength(block.head.length);
    }
  });

  it.each(embedded)("%s %s links to headings that exist", (language, name, shown) => {
    for (const one of shown.blocks!.flatMap(contents).flatMap(flat)) {
      const to = one.kind === "link" ? follow(name, one.to) : null;
      const target = to && pageOf(language, to.page);
      if (to?.part && target?.blocks) expect(headingsOf(target).map((h) => h.id)).toContain(to.part);
    }
  });

  it("follows a link from its page, and none out of the documentation", () => {
    expect(follow("guide/start", "github.md#x")).toEqual({ page: "guide/github", part: "x" });
    expect(follow("guide/start", "../install.md")).toEqual({ page: "install", part: null });
    expect(follow("glossary", "guide/start.md")).toEqual({ page: "guide/start", part: null });
    expect(follow("guide/start", "../../../specs/spec-x.md")).toBeNull();
    expect(follow("guide/start", "https://example.com")).toBeNull();
  });

  it("finds a heading again in the other language", () => {
    const there = translate(place("guide/repository#add-the-deploy-key"), "fr");
    expect(there.part).toBe("ajouter-la-clé-de-déploiement");
    expect(translate(there, "en").part).toBe("add-the-deploy-key");
    expect(translate(place("guide/repository#nothing"), "fr").part).toBeNull();
  });

  it("searches the text without accents or case, every word", () => {
    const names = (query: string) => search("fr", query).flatMap((p) => p.pages.map((q) => q.name));
    expect(names("CLE deploiement write")).toContain("guide/repository");
    expect(names("spillway-log")).toContain("spillway-log");
    expect(names("zzzz")).toEqual([]);
    expect(names("  ")).toHaveLength(pagesOf("fr").length);
  });
});

describe("a link out of the documentation", () => {
  const show = (source: string) => {
    const root = document.body.appendChild(document.createElement("div"));
    const props = { blocks: parse(source), page: "guide/start", prefix: "p", under: 2, address: () => "#", table: String };
    const app = createApp(() => h(DocumentationText, props));
    app.mount(root);
    return { root, end: () => (app.unmount(), root.remove()) };
  };

  it("opens another site in the browser, and says so", () => {
    const { root, end } = show("See [minisign](https://example.com/minisign/) first.");
    const link = within(root).getByRole("link", { name: /^minisign.*\(s'ouvre dans le navigateur\)$/ });
    for (const [name, value] of Object.entries({ href: "https://example.com/minisign/", title: "https://example.com/minisign/", target: "_blank", rel: "noreferrer" })) {
      expect(link.getAttribute(name)).toBe(value);
    }
    end();
  });

  it.each(["../../../specs/spec-x.md", "javascript:void", "https://github.com@other.example/"])("keeps only the words of %s", (to) => {
    const { root, end } = show(`See [this](${to}) first.`);
    expect(within(root).queryByRole("link")).toBeNull();
    expect(root.textContent).toBe("See this first.");
    end();
  });
});

describe("the page that helps", () => {
  const configuration = ["github", "providers", "approvals", "versions", "limits", "alerts", "notifications", "shortcuts"];
  const all = [
    ...[...screens, ...places, ...followed].flatMap((screen) => [{ screen, item: null }, { screen, item: "one" }]),
    ...configuration.map((item) => ({ screen: "configuration" as const, item })),
    ...["1", "2", "3", "9"].map((item) => ({ screen: "welcome" as const, item })),
  ];
  it.each(all)("exists for $screen $item", (route) => {
    const { page: name, part } = helpFor(route);
    const shown = pageOf("en", name);
    expect(shown).not.toBeNull();
    if (part !== null) expect(headingsOf(shown!).map((h) => h.id)).toContain(part);
  });

  it.each([...Object.values(setupTopic), ...Object.values(repositoryTopic)])("exists for a guided step: %s", (topic) => {
    const { page: name, part } = place(topic);
    expect(headingsOf(pageOf("en", name)!).map((h) => h.id)).toContain(part);
  });

  it("is that of what the screen is for", () => {
    const of = (screen: Route["screen"], item: string | null = null) => topicOf({ screen, item });
    expect(of("groups", "shop")).toBe("guide/groups");
    expect(of("approvals")).toBe("guide/workspaces#commands-to-approve");
    expect(of("configuration", "approvals")).toBe("guide/workspaces#commands-to-approve");
    expect(of("brief", "acme/demo")).toBe("guide/start#describe-the-project");
    expect(of("projects", "demo")).toBe("guide/repository");
  });

  it("is found from the code of an error, or from the words of the core", () => {
    expect(helpForError("limit_reached")?.part).toBe("a-workspace");
    expect(helpForError("unreachable", "connection timed out")?.part).toBe("an-environment");
    expect(helpForError("failed", "sorry, the deploy key cannot write to it")?.part).toBe("deploying-a-project");
    expect(helpForError("git_key_refused")?.part).toBe("deploying-a-project");
    expect(helpForError("app_not_installed")?.part).toBe("github");
    expect(helpForError("failed", "the line is busy today")).toBeNull();
    expect(helpForError("failed")).toBeNull();
    expect(helpForError(null)).toBeNull();
  });

  it("knows the code of an error the view explains, and none that it does not", () => {
    const { blocks } = pageOf("en", "guide/troubleshooting")!;
    const words = blocks!.flatMap((b) => (b.kind === "table" ? b.rows.map(([known]) => known!) : [])).flat();
    const codes = words.flatMap((w) => (w.kind === "code" && /^[a-z]+_[a-z_]+$/.test(w.text) ? [w.text] : []));
    expect(codes.length).toBeGreaterThan(20);
    expect(codes.filter((code) => !(code in failureText))).toEqual([]);
  });
});

const article = () => within(page.getByRole("article"));
const panel = () => page.queryByRole("complementary", { name: "Aide de cet écran" });
const focused = () => document.activeElement;

describe("the section", () => {
  it("opens with g d on its first page, and follows links and the search", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/overview");
    await page.findByRole("contentinfo");
    await user.keyboard("gd");
    await page.findByRole("heading", { level: 1, name: "Documentation" });
    expect(article().getByRole("heading", { level: 2, name: "Démarrer" })).toBeTruthy();
    expect(page.queryByRole("button", { name: "Aide de cet écran" })).toBeNull();
    expect(await axeViolations()).toEqual([]);

    await user.click(article().getByRole("link", { name: "ajoutez sur GitHub" }));
    await expect.poll(() => focused()?.textContent).toBe("Ajouter la clé de déploiement");
    expect(document.title).toBe("Régler un dépôt · Documentation · Spillway");

    const list = within(page.getByRole("navigation", { name: "Pages de la documentation" }));
    await user.type(list.getByRole("textbox", { name: "Rechercher dans la documentation" }), "device flow");
    expect(list.getByRole("status").textContent).toMatch(/^\d pages trouvées\.$/);
    await user.click(list.getByRole("link", { name: "Configurer GitHub" }));
    await expect.poll(() => focused()?.textContent).toBe("Configurer GitHub");
    await user.type(list.getByRole("textbox"), " zzz");
    expect(list.getByRole("status").textContent).toBe("Aucune page ne correspond.");
  });

  it("changes language in place, and opens the same heading online", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    const opened = vi.spyOn(client, "openDocumentation");
    mount(client, "#/docs/guide%2Frepository/add-the-deploy-key");
    await user.click(await page.findByRole("button", { name: "English" }));
    expect(article().getByRole("heading", { level: 3, name: "Add the deploy key" })).toBeTruthy();
    expect(page.getByRole("article").lang).toBe("en");
    await user.click(article().getByRole("button", { name: /^Open online/ }));
    expect(opened).toHaveBeenLastCalledWith("en", "guide/repository", "add-the-deploy-key");
    await user.click(article().getByRole("button", { name: "Français" }));
    await user.click(article().getByRole("button", { name: /^Ouvrir en ligne/ }));
    expect(opened).toHaveBeenLastCalledWith("fr", "guide/repository", "ajouter-la-clé-de-déploiement");
  });

  it("says that a reference page is online, and when there is no network", async () => {
    const user = userEvent.setup();
    const client = fakeClient();
    vi.spyOn(client, "openDocumentation").mockRejectedValue(new Error("cannot run xdg-open (failed)"));
    mount(client, "#/docs/install");
    await page.findByRole("heading", { level: 2, name: "Installation et mises à jour" });
    await user.click(article().getByRole("button", { name: /^Ouvrir en ligne/ }));
    expect((await page.findByRole("alert")).textContent).toContain("cannot run xdg-open");

    const online = vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
    window.dispatchEvent(new Event("offline"));
    await expect.poll(() => article().queryByText(/^Pas de connexion/)).toBeTruthy();
    expect(article().queryByRole("button", { name: /^Ouvrir en ligne/ })).toBeNull();
    online.mockRestore();
  });

  it("shows its first page for an unknown name", async () => {
    mount(fakeClient(), "#/docs/..%2Fsecret/%E0%A4%A");
    expect(await page.findByRole("heading", { level: 2, name: "Démarrer" })).toBeTruthy();
  });
});

describe("the help panel", () => {
  const button = () => page.findByRole("button", { name: "Aide de cet écran" });

  it("opens on the page of the screen, takes the focus and gives it back on Escape", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/workspaces/local%2Fdemo-site-fix-login");
    await user.click(await button());
    await expect.poll(() => focused()?.textContent).toBe("Ateliers");
    expect(panel()!.contains(focused())).toBe(true);
    expect((await button()).getAttribute("aria-expanded")).toBe("true");
    expect(await axeViolations()).toEqual([]);
    await user.keyboard("{Escape}");
    await expect.poll(panel).toBeNull();
    expect(focused()).toBe(await button());
  });

  it("opens and closes with h, and follows the screen without taking the focus", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/workspaces/local%2Fdemo-site-fix-login");
    await page.findByRole("contentinfo");
    await user.keyboard("h");
    await expect.poll(panel).toBeTruthy();
    await user.click(page.getByRole("link", { name: "Règles" }));
    await expect.poll(() => within(panel()!).queryByRole("heading", { level: 2, name: "Règles" })).toBeTruthy();
    await expect.poll(() => focused()?.tagName).toBe("H1");
    await user.keyboard("h");
    await expect.poll(panel).toBeNull();
  });

  it("goes on in the section, at the same place", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/runners");
    await user.click(await button());
    await expect.poll(() => focused()?.textContent).toBe("Rôles");
    await user.click(page.getByRole("button", { name: "Ouvrir dans Documentation" }));
    await expect.poll(() => focused()?.id).toBe("doc-rôles");
    expect(panel()).toBeNull();
  });

  it("explains an error it knows, and goes back to it", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/environments/dev-server-2");
    const what = await page.findByRole("button", { name: "Que faire ?" });
    await user.click(what);
    await expect.poll(() => focused()?.textContent).toBe("Un environnement");
    await user.click(page.getByRole("button", { name: "Fermer l'aide" }));
    await expect.poll(focused).toBe(what);
  });

  it("explains a failure below its sentence, which is announced without the button", async () => {
    const client = fakeClient();
    client.checkEnvironment = () => Promise.reject(new CommandFailure("unreachable", "ended with status 255"));
    mount(client, "#/environments/dev-server-1");
    const user = userEvent.setup();
    await user.click(await page.findByRole("button", { name: "Vérifier la connexion" }));
    const said = await page.findByRole("alert");
    expect(within(said).queryByRole("button")).toBeNull();
    await user.click(within(said.parentElement!).getByRole("button", { name: "Que faire ?" }));
    await expect.poll(() => focused()?.textContent).toBe("Un environnement");
  });

  it("offers no help in a dialog, which the panel would open under", async () => {
    const drawn = (role?: string) => {
      const root = document.body.appendChild(document.createElement("div"));
      if (role) root.setAttribute("role", role);
      const app = createApp(FailureNote, { failure: explain(new CommandFailure("busy")) });
      app.provide(helpKey, () => undefined);
      app.mount(root);
      return nextTick().then(() => within(root).queryByRole("button", { name: "Que faire ?", hidden: true }));
    };
    expect(await drawn()).not.toBeNull();
    expect(await drawn("dialog")).toBeNull();
    expect(await drawn("alertdialog")).toBeNull();
  });

  it("helps during the first launch, without the way to the section", async () => {
    const user = userEvent.setup();
    mount(fakeClient(), "#/welcome/2");
    await page.findByRole("heading", { level: 1, name: "Bienvenue dans Spillway" });
    await user.click(await button());
    await expect.poll(() => focused()?.textContent).toBe("Configurer GitHub");
    expect(page.queryByRole("button", { name: "Ouvrir dans Documentation" })).toBeNull();
    expect(await axeViolations()).toEqual([]);
  });
});
