// Refuses a change of the tokens without a new version and its entry in the changelog.
// usage: node design-system/check-version.ts [<the tokens before the change>]
//   without a file: there were no tokens before
import { readFileSync } from "node:fs";

import { versionProblems } from "./version.ts";

const own = (file: string) => readFileSync(new URL(file, import.meta.url), "utf8");
const previous = process.argv[2];
const problems = versionProblems(
  previous === undefined ? undefined : JSON.parse(readFileSync(previous, "utf8")),
  JSON.parse(own("spillway.tokens.json")),
  own("CHANGELOG.md"),
);
for (const problem of problems) console.error(`design system: ${problem}`);
process.exitCode = problems.length === 0 ? 0 : 1;
