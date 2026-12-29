import { defineConfig } from '@playwright/test';

import {mkdtempSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';

// The launcher alone creates this private rendezvous for the disposable test DB.
if (!process.env.TEST_WORKER_INDEX) {
  process.env.CREWBIT_E2E_OWNER = crypto.randomUUID();
  // CI only: hand the run's throw-away owner secret to the diagnostics sanitizer (outside the uploaded directories).
  if (process.env.RUNNER_TEMP) writeFileSync(join(process.env.RUNNER_TEMP, 'crewbit-e2e-owner'), process.env.CREWBIT_E2E_OWNER, { mode: 0o600 });
  process.env.CREWBIT_E2E_HINT = join(mkdtempSync(join(tmpdir(),'crewbit-e2e-hint-')),'path');
}

export default defineConfig({
  testDir: './tests',
  forbidOnly: Boolean(process.env.CI),
  retries: 0,
  // Same snapshot names as before the projects were introduced (the project name is not part of the path).
  snapshotPathTemplate: '{snapshotDir}/{testFileDir}/{testFileName}-snapshots/{arg}{-snapshotSuffix}{ext}',
  workers: 1,
  // Failure diagnostics (#207 Slice 3a): traces and screenshots are kept only for failing tests (nothing is stored for green
  // runs) and an HTML report is written next to them. They live in test-results/ and playwright-report/ (git-ignored).
  // CI uploads them (failure only, scrubbed by scripts/sanitize_playwright.py, 7 days) - see TESTING.md.
  reporter: process.env.CI ? [['list'], ['html', { open: 'never' }]] : 'list',
  use: { baseURL: 'http://127.0.0.1:18080', browserName: 'chromium', headless: true, trace: 'retain-on-failure', screenshot: 'only-on-failure' },
  // Two disposable servers. "main": scheduler explicitly OFF (CREWBIT_SCHEDULER=off), shared by the ordinary suite.
  // "scheduler": its own port and data directory, scheduler explicitly ON, used only by tests that exercise the real
  // scheduling loop. Neither depends on the incidental absence of Engines or Brains.
  projects: [
    { name: 'main', testMatch: /foundation\.spec\.ts$/ },
    { name: 'scheduler', testMatch: /scheduler\.spec\.ts$/, use: { baseURL: 'http://127.0.0.1:18081' } },
  ],
  webServer: [
    { command: 'python3 ../scripts/e2e_server.py', url: 'http://127.0.0.1:18080/healthz', reuseExistingServer: false, timeout: 180_000 },
    {
      command: 'python3 ../scripts/e2e_server.py',
      url: 'http://127.0.0.1:18081/healthz',
      reuseExistingServer: false,
      timeout: 180_000,
      env: { ...process.env as Record<string, string>, CREWBIT_E2E_SCHEDULER: 'on', CREWBIT_E2E_PORT: '18081', CREWBIT_E2E_HINT: '' },
    },
  ],
});
