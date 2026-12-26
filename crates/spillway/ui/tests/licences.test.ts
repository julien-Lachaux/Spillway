import { readFileSync } from "node:fs";

import { createApp } from "vue";
import { describe, expect, it } from "vitest";

import FontLicences from "../src/components/FontLicences.vue";

describe("the licence of the bundled fonts", () => {
  it.each(["ibm-plex-sans", "ibm-plex-mono", "rubik"])("is shown whole for %s", (family) => {
    const shipped = readFileSync(`node_modules/@fontsource/${family}/LICENSE`, "utf8");
    const root = document.createElement("div");
    const app = createApp(FontLicences);
    app.mount(root);
    const shown = [...root.querySelectorAll("pre")].map((pre) => pre.textContent);
    app.unmount();
    expect(shown).toContain(shipped);
    expect(shipped).toContain("SIL OPEN FONT LICENSE Version 1.1");
  });
});
