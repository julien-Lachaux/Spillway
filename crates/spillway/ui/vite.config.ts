import vue from "@vitejs/plugin-vue";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [vue()],
  // The application's content security policy takes no `data:` address: every asset is a file.
  build: { assetsInlineLimit: 0 },
  test: {
    environment: "jsdom",
    // axe and a full screen take seconds on a loaded runner.
    testTimeout: 60_000,
    include: ["tests/**/*.test.ts"],
  },
});
