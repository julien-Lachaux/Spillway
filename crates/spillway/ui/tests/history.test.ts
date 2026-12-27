import { createApp, h, nextTick } from "vue";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { useHistory } from "../src/route";

let app: ReturnType<typeof createApp> | undefined;
const start = () => {
  let found!: ReturnType<typeof useHistory>;
  app = createApp({
    setup() {
      found = useHistory();
      return () => h("div");
    },
  });
  app.mount(document.createElement("div"));
  return found;
};
const visit = async (hash: string) => {
  location.hash = hash;
  await new Promise((done) => window.addEventListener("hashchange", done, { once: true }));
  await nextTick();
};
const go = async (move: () => void) => {
  const moved = new Promise((done) => window.addEventListener("hashchange", done, { once: true }));
  move();
  await moved;
};

beforeEach(() => history.replaceState(null, "", "#/overview"));
afterEach(() => app?.unmount());

describe("what is behind and ahead of a screen", () => {
  it("counts the screens behind, and the ones left ahead after going back", async () => {
    const { depth, furthest } = start();
    expect([depth.value, furthest.value]).toEqual([0, 0]);
    await visit("#/projects");
    await visit("#/runners");
    expect([depth.value, furthest.value]).toEqual([2, 2]);
    await go(() => history.back());
    expect([depth.value, furthest.value]).toEqual([1, 2]);
    await go(() => history.forward());
    expect([depth.value, furthest.value]).toEqual([2, 2]);
  });

  it("forgets what was ahead when another screen is opened", async () => {
    const { depth, furthest } = start();
    await visit("#/projects");
    await visit("#/runners");
    await go(() => history.back());
    await go(() => history.back());
    await visit("#/journal");
    expect([depth.value, furthest.value]).toEqual([1, 1]);
  });
});
