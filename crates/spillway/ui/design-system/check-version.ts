// Refuses a change of the tokens or of a component without its version and its entry in the changelog.
// usage: node design-system/check-version.ts [<the folder of the view before the change>]
//   without a folder: there was no design system before
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { componentsOf } from "./components.ts";
import { versionProblems, type Release } from "./version.ts";

const release = (view: string): Release => ({
  tokens: JSON.parse(readFileSync(join(view, "design-system/spillway.tokens.json"), "utf8")),
  components: componentsOf(view),
});
const view = fileURLToPath(new URL("..", import.meta.url));
const previous = process.argv[2];
const problems = versionProblems(
  previous === undefined ? undefined : release(previous),
  release(view),
  readFileSync(join(view, "design-system/CHANGELOG.md"), "utf8"),
);
for (const problem of problems) console.error(`design system: ${problem}`);
process.exitCode = problems.length === 0 ? 0 : 1;
