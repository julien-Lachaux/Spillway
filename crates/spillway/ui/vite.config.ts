import vue from "@vitejs/plugin-vue";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [vue()],
  test: {
    environment: "jsdom",
    // axe and a full screen take seconds on a loaded runner.
    testTimeout: 60_000,
    include: ["tests/**/*.test.ts"],
  },
});
