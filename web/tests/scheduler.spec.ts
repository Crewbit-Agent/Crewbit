import { expect, test } from '@playwright/test';
import { registerIsolationGuard } from './isolation';
import { registerSchedulerLoopTests } from './scheduler-loop';

// Dedicated server with the scheduler ON (playwright.config.ts, project "scheduler"): a fresh database, so the owner is
// set up first, through the same public setup API the product uses.
const ownerSecret = process.env.CREWBIT_E2E_OWNER!;
test('scheduler server: the owner is set up and the scheduler loop is running', async ({ request, baseURL }) => {
  const origin = new URL(baseURL!).origin;
  const status = await request.get('/api/v1/auth/status');
  expect(status.ok()).toBe(true);
  if (!(await status.json()).initialized) { // idempotent: the same server may serve repeated runs
    const setup = await request.post('/api/v1/auth/setup', { headers: { origin }, data: { password: ownerSecret } });
    expect([200, 201, 204], await setup.text()).toContain(setup.status());
  }
  const login = await request.post('/api/v1/auth/login', { headers: { origin }, data: { password: ownerSecret } });
  expect(login.status()).toBe(200);
  const state = await (await request.get('/api/v1/crew-scheduler')).json();
  expect(state.dispatch.reason).not.toBe('SCHEDULER_NOT_RUNNING');
});
registerIsolationGuard();
registerSchedulerLoopTests();
