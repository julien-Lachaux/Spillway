// The head of the page of a component, and its history: read from the design system, never copied.
import { useOf } from "@storybook/addon-docs/blocks";

import changelog from "../design-system/CHANGELOG.md?raw";
import { historyOf } from "../design-system/changelog";
import type { ComponentEntry } from "../design-system/components";
import { componentOf, usersOf } from "./components";

const words = {
  status: {
    stable: "stable",
    experimental: "expérimental · experimental",
    deprecated: "déprécié · deprecated",
  },
  kind: { basic: "Composant basique · Basic", complex: "Composant complexe · Complex" },
};

function useComponent(): { name: string; entry: ComponentEntry } | null {
  const { preparedMeta } = useOf("meta", ["meta"]);
  const name = preparedMeta.title.split("/").at(-1)!;
  const entry = componentOf(name);
  return entry ? { name, entry } : null;
}

const names = (list: string[]) =>
  list.map((name) => (
    <span key={name}>
      <code>{name}</code>{" "}
    </span>
  ));

/** The words between backquotes are code. */
const written = (rule: string) =>
  rule.split("`").map((part, index) => (index % 2 === 1 ? <code key={index}>{part}</code> : part));

export function ComponentSheet() {
  const component = useComponent();
  if (!component) return null;
  const { name, entry } = component;
  const users = usersOf(name);
  return (
    <>
      <h1>{name}</h1>
      <p>
        <span className="chip">{words.kind[entry.kind]}</span>{" "}
        <span className="chip">{entry.version}</span>{" "}
        <span className="chip">{words.status[entry.status]}</span>
      </p>
      {entry.parts.length > 0 && <p>Composé de · Made of : {names(entry.parts)}</p>}
      {users.length > 0 && <p>Utilisé par · Used by : {names(users)}</p>}
      {(["fr", "en"] as const).map((language) => (
        <section key={language} lang={language}>
          <h2>{language === "fr" ? "Usage" : "Use"}</h2>
          <p>{entry.summary[language]}</p>
          <ul>
            {entry.rules[language].map((rule) => (
              <li key={rule}>{written(rule)}</li>
            ))}
          </ul>
        </section>
      ))}
    </>
  );
}

export function ComponentHistory() {
  const component = useComponent();
  if (!component) return null;
  return (
    <>
      <h2>Historique · History</h2>
      <ul lang="en">
        {historyOf(changelog, component.name).map(({ version, release, what }) => (
          <li key={version}>
            <strong>{version}</strong> (design system {release}) : {what}
          </li>
        ))}
      </ul>
    </>
  );
}
