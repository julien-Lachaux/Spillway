/** The text of the entry of a version, or undefined when there is none. */
export function entryOf(changelog: string, version: string): string | undefined {
  const lines = changelog.split(/\r?\n/);
  const heading = lines.indexOf(`## ${version}`);
  if (heading === -1) return undefined;
  const next = lines.findIndex((line, i) => i > heading && line.startsWith("## "));
  return lines.slice(heading + 1, next === -1 ? undefined : next).join("\n").trim();
}

export interface ComponentChange {
  version: string;
  /** The version of the design system it came with. */
  release: string;
  what: string;
}

/** The lines `- <component> <version>: <what>` of the changelog, the latest first. */
export function historyOf(changelog: string, component: string): ComponentChange[] {
  const found: ComponentChange[] = [];
  let release = "";
  for (const line of changelog.split(/\r?\n/)) {
    if (line.startsWith("## ")) release = line.slice(3);
    const change = /^- (\w+) (\d+\.\d+\.\d+): (.+)$/.exec(line);
    if (change?.[1] === component) found.push({ version: change[2]!, release, what: change[3]! });
  }
  return found;
}
