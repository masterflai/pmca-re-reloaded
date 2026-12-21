import { defineConfig } from "@playwright/test";

const origin = "http://127.0.0.1:4179";

export default defineConfig({
  testDir: "./tests",
  use: { baseURL: origin },
  webServer: {
    command: "npm run dev -- --host 127.0.0.1 --port 4179 --bypass-lock",
    url: origin,
  },
});
