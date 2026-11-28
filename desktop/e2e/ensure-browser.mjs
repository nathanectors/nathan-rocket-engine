import { existsSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { chromium } from '@playwright/test';
// Avoid touching a shared, already-installed browser cache on every test invocation.
if (!existsSync(chromium.executablePath())) {
  const result = spawnSync(
    process.execPath,
    ['node_modules/playwright/cli.js', 'install', 'chromium'],
    { stdio: 'inherit' },
  );
  process.exit(result.status ?? 1);
}
