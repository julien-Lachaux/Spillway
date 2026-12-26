import { defineConfig, devices } from "@playwright/test";

const address = "http://127.0.0.1:4173";

/**
 * End-to-end tests of the built view, with its fake client, in the browsers of the official
 * Playwright image (README). Chromium stands for the Windows webview, WebKit for the Linux and
 * macOS ones: neither is the webview itself.
 */
export default defineConfig({
  testDir: "e2e",
  forbidOnly: !!process.env.CI,
  fullyParallel: true,
  reporter: "list",
  // A screen with its axe run takes seconds on a loaded machine.
  timeout: 120_000,
  expect: { timeout: 20_000 },
  workers: 3,
  use: { baseURL: address, locale: "fr-FR", timezoneId: "Europe/Paris" },
  projects: [
    { name: "chromium", use: devices["Desktop Chrome"] },
    { name: "webkit", use: devices["Desktop Safari"] },
  ],
  // The build, not the development server: run `npm run build` first.
  webServer: {
    command: "npm run preview -- --host 127.0.0.1 --port 4173 --strictPort",
    url: address,
    reuseExistingServer: false,
  },
});
