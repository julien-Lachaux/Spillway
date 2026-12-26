// The documentation of docs/ in the application: the guide and the glossary are part of it, and read
// without a network; the reference is online. A page is named by its path, `guide/start`.
import { shallowRef } from "vue";

import { parse, plain, type Block } from "./markdown";

export const languages = ["fr", "en"] as const;
export type Language = (typeof languages)[number];

export interface Page {
  name: string;
  title: string;
  /** What the page says, without its title; `null`: it is read online. */
  blocks: Block[] | null;
}
export interface Part {
  title: string;
  pages: Page[];
}

const files = import.meta.glob<string>(
  ["../../../../../docs/{en,fr}/guide/*.md", "../../../../../docs/{en,fr}/{glossary,SUMMARY}.md"],
  { query: "?raw", import: "default", eager: true },
);
const read = (language: Language, name: string) => files[`../../../../../docs/${language}/${name}.md`];

/** The parts of the summary, in its order. The home page of the site is not one of its entries. */
function partsOf(language: Language): Part[] {
  const parts: Part[] = [];
  for (const block of parse(read(language, "SUMMARY")!).slice(1)) {
    if (block.kind === "heading") parts.push({ title: plain(block.content), pages: [] });
    if (block.kind !== "list") continue;
    for (const [link] of block.items) {
      if (link?.kind !== "link") continue;
      const name = link.to.replace(/\.md$/, "");
      const source = read(language, name);
      // Its title is shown apart, and the link to the other language is the choice of language.
      const blocks = source === undefined ? null : parse(source).slice(2);
      parts.at(-1)?.pages.push({ name, title: plain(link.content), blocks });
    }
  }
  return parts;
}

export const documentation: Record<Language, Part[]> = { fr: partsOf("fr"), en: partsOf("en") };

export const pagesOf = (language: Language): Page[] => documentation[language].flatMap((p) => p.pages);
export const pageOf = (language: Language, name: string): Page | null =>
  pagesOf(language).find((p) => p.name === name) ?? null;

export type Heading = Extract<Block, { kind: "heading" }>;
export const headingsOf = (page: Page): Heading[] =>
  (page.blocks ?? []).filter((b): b is Heading => b.kind === "heading");

/** A page, and maybe one of its headings. */
export interface Place {
  page: string;
  part: string | null;
}
export function place(topic: string): Place {
  const [page = "", part] = topic.split("#");
  return { page, part: part || null };
}

/**
 * The same heading in another language. Both have the same headings in the same order (CI refuses
 * otherwise), so its rank finds it. A page that is online keeps the heading of the link.
 */
export function translate({ page, part }: Place, to: Language): Place {
  if (part === null) return { page, part };
  const target = pageOf(to, page);
  if (!target?.blocks) return { page, part };
  for (const language of languages) {
    const rank = headingsOf(pageOf(language, page)!).findIndex((h) => h.id === part);
    if (rank >= 0) return { page, part: headingsOf(target)[rank]?.id ?? null };
  }
  return { page, part: null };
}

/** Where a link of a page leads: another page, or `null` out of the documentation. */
export function follow(from: string, to: string): Place | null {
  const [path = "", part] = to.split("#");
  const folders = from.split("/").slice(0, -1);
  if (path === "") return { page: from, part: part || null };
  for (const step of path.split("/")) {
    if (step === "..") {
      if (folders.pop() === undefined) return null;
    } else if (step !== ".") folders.push(step);
  }
  const page = folders.join("/").replace(/\.md$/, "");
  return pageOf("en", page) ? { page, part: part || null } : null;
}

const everything = (block: Block): string => {
  switch (block.kind) {
    case "code":
      return block.text;
    case "list":
      return block.items.map(plain).join(" ");
    case "table":
      return [block.head, ...block.rows].flat().map(plain).join(" ");
    default:
      return plain(block.content);
  }
};
/** Without accents or case: what is typed may have none. */
const folded = (text: string) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

/** The parts, with the pages that hold every word of `query`. A page online is found by its title. */
export function search(language: Language, query: string): Part[] {
  const words = folded(query).split(/\s+/).filter(Boolean);
  return documentation[language]
    .map((part) => ({
      ...part,
      pages: part.pages.filter((page) => {
        const said = folded([page.title, ...(page.blocks ?? []).map(everything)].join(" "));
        return words.every((word) => said.includes(word));
      }),
    }))
    .filter((part) => part.pages.length > 0);
}

const KEY = "spillway.documentation.language";
function kept(): Language {
  try {
    return languages.find((l) => l === localStorage.getItem(KEY)) ?? "fr";
  } catch {
    return "fr";
  }
}
/** The language read, the same in the section and in the help panel. */
export const language = shallowRef<Language>(kept());
export function choose(chosen: Language): void {
  language.value = chosen;
  try {
    localStorage.setItem(KEY, chosen);
  } catch {
    // Kept until the window closes.
  }
}
