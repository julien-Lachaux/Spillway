// Writes src/tokens.css from the tokens: `npm run tokens`. tests/tokens.test.ts refuses a file that
// is not up to date.
import { readFileSync, writeFileSync } from "node:fs";

import { tokensCss } from "./css.ts";

const source = JSON.parse(
  readFileSync(new URL("spillway.tokens.json", import.meta.url), "utf8"),
) as Record<string, unknown>;
writeFileSync(new URL("../src/tokens.css", import.meta.url), await tokensCss(source));
