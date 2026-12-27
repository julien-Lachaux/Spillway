import { defineConfig, devices } from "@playwright/test";

const address = "http://127.0.0.1:4175";

/** Every story of the built Storybook, in the browser of the official Playwright image (README). */
export default defineConfig({
  testDir: "e2e-storybook",
  forbidOnly: !!process.env.CI,
  fullyParallel: true,
  reporter: "list",
  timeout: 60_000,
  workers: 3,
  // One set of pictures: those of the browser of the image.
  snapshotPathTemplate: "{testDir}/pictures/{arg}{ext}",
  use: {
    ...devices["Desktop Chrome"],
    baseURL: address,
    locale: "fr-FR",
    timezoneId: "Europe/Paris",
    viewport: { width: 1280, height: 600 },
    contextOptions: { reducedMotion: "reduce" },
  },
  // The build: run `npm run storybook:build` first.
  webServer: {
    // Vite refuses a second preview in the same folder, and the one of the end-to-end tests may still
    // be stopping. The two serve different folders on different ports.
    command: "npx vite preview --outDir storybook-static --host 127.0.0.1 --port 4175 --strictPort --bypass-lock",
    url: address,
    reuseExistingServer: false,
  },
});
