import { defineConfig } from '@playwright/test';

import {mkdtempSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';

// The launcher alone creates this private rendezvous for the disposable test DB.
if (!process.env.TEST_WORKER_INDEX) {
  process.env.CREWBIT_E2E_OWNER = crypto.randomUUID();
  process.env.CREWBIT_E2E_HINT = join(mkdtempSync(join(tmpdir(),'crewbit-e2e-hint-')),'path');
}

export default defineConfig({
  testDir: './tests',
  forbidOnly: Boolean(process.env.CI),
  retries: 0,
  workers: 1,
  use: { baseURL: 'http://127.0.0.1:18080', browserName: 'chromium', headless: true },
  webServer: {
    command: 'python3 ../scripts/e2e_server.py',
    url: 'http://127.0.0.1:18080/healthz',
    reuseExistingServer: false,
    timeout: 180_000,
  },
});
