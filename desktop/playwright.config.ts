import { chromium, defineConfig } from '@playwright/test';
export default defineConfig({
  testDir: './e2e',
  fullyParallel: false,
  workers: 1,
  timeout: 30000,
  use: {
    baseURL: 'http://127.0.0.1:1430',
    viewport: { width: 1440, height: 1100 },
    headless: true,
    launchOptions: { executablePath: chromium.executablePath() },
  },
  webServer: [
    {
      command: 'node e2e/serve-ui.mjs',
      url: 'http://127.0.0.1:1430',
      reuseExistingServer: false,
    },
    {
      command:
        'cargo run --manifest-path ../Cargo.toml --locked -p lab-host --features ui-test --bin ux-simulator-server -- --simulator-ui-test',
      url: 'http://127.0.0.1:1431',
      reuseExistingServer: false,
      timeout: 120000,
    },
  ],
});
