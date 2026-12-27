import type { Meta } from "@storybook/vue3-vite";

import { scenario } from "./scenarios";
import { parameters, screen } from "./screen";

const meta: Meta = { id: "screens-welcome", title: "Écrans/Premier lancement", tags: ["!autodocs"], parameters };
export default meta;

export const First = screen("Premier lancement", "#/overview", { scenario: "first" });
/** Left at its second step: the next start opens there. */
const first = scenario("first").configuration!;
export const Resumed = screen("Repris à la deuxième étape", "#/overview", {
  scenario: "first",
  data: { configuration: { ...first, welcome: { closed: false, skipped: ["environment"], step: "github" } } },
});
