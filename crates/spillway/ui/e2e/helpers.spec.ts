// The gestures the other tests rest on, checked on a page of their own, in every engine.
import { animationsOf, dragBy, expect, restAt, test } from "./fixtures";

const probe = `
  <style>
    body { margin: 0; }
    #handle { position: absolute; left: 100px; top: 100px; width: 10px; height: 100px; touch-action: none; }
    #edge { position: absolute; left: 0; top: 0; width: 10px; height: 50px; }
    /* Away from the two others: as wide as the page, it would sweep over the edge as it turns. */
    i { position: absolute; left: 300px; top: 300px; width: 10px; }
    @keyframes turn { to { transform: rotate(1turn); } }
    @media (prefers-reduced-motion: no-preference) { i { animation: turn 1s linear infinite; } }
  </style>
  <div id="handle"></div><div id="edge"></div><i>·</i><output></output>
  <script>
    const handle = document.querySelector("#handle");
    const output = document.querySelector("output");
    let from = null;
    handle.onpointerdown = (e) => { from = e.clientX; handle.setPointerCapture(e.pointerId); e.preventDefault(); };
    handle.onpointerup = (e) => { output.textContent = String(e.clientX - from); };
    let timer;
    const edge = document.querySelector("#edge");
    edge.onpointerenter = () => { timer = setTimeout(() => { output.textContent = "rested"; }, 250); };
    edge.onpointerleave = () => clearTimeout(timer);
  </script>`;

test("a drag keeps its pointer to the end, beyond what it started on", async ({ page }) => {
  await page.setContent(probe);
  await dragBy(page, page.locator("#handle"), 120);
  await expect(page.locator("output")).toHaveText("120");
});

test("a delay of the pointer is counted on the clock of the page", async ({ page }) => {
  await page.clock.install();
  await page.setContent(probe);
  await restAt(page, 4, 20, 200);
  await restAt(page, 300, 20, 500);
  await expect(page.locator("output")).toHaveText("");
  // Real time passing over the delay changes nothing: the clock of the page is stopped.
  await restAt(page, 4, 20, 200);
  await page.waitForTimeout(120);
  await expect(page.locator("output")).toHaveText("");
  await restAt(page, 4, 20, 60);
  await expect(page.locator("output")).toHaveText("rested");
});

test("an animation is seen, and none for who asks for less motion", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.setContent(probe);
  await expect.poll(() => animationsOf(page.locator("body"))).toEqual(["turn"]);
  await page.emulateMedia({ reducedMotion: "reduce" });
  await expect.poll(() => animationsOf(page.locator("body"))).toEqual([]);
});
