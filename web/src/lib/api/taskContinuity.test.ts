import { describe, expect, it } from 'vitest';
import { budgetExact, codeText, contLabel, emptyProgress, percentText, remaining, treeSummary, verificationLabel, verificationOf, type Budget, type Evidence } from './taskContinuity';

const ev = (kind: string, verified: boolean): Evidence => ({ kind, reference: 'r', digest: null, verified });
const budget = (over: Partial<Budget['usage']> = {}): Budget => ({
  budget: { limits: { executions: 3, requests: 90, tokens: 300000, duration_s: 1800, fallbacks: 0 }, explicit: false, row_version: 0, set_by: null, updated_at: null, default_rule: '' },
  usage: { charged: { executions: 1, requests: 30, tokens: 100000, duration_s: 600, fallbacks: 0 }, unmeasured_executions: 0, in_flight: 0, measured_input_tokens: 10, measured_output_tokens: 5, ...over },
  next_execution_would_exceed: null, cost: { tracked: false, reason: '' }, unknown_usage_rule: '',
});

describe('verification vocabulary (never stronger than the evidence)', () => {
  it('a crew claim is only Crew-reported, even with unverified evidence', () => {
    expect(verificationOf({ state: 'claimed', evidence: [ev('commit', false)] })).toBe('crew_reported');
    expect(verificationLabel('crew_reported', true)).toBe('Crew-reported');
  });
  it('pending, stale and invalidated map one to one', () => {
    expect(verificationOf({ state: 'pending', evidence: [] })).toBe('pending');
    expect(verificationOf({ state: 'stale', evidence: [] })).toBe('stale');
    expect(verificationOf({ state: 'invalidated', evidence: [] })).toBe('invalidated');
  });
  it('verified needs evidence the backend or the owner confirmed; otherwise it is Unavailable, not verified', () => {
    expect(verificationOf({ state: 'verified', evidence: [ev('artifact', true)] })).toBe('backend_verified');
    expect(verificationOf({ state: 'verified', evidence: [ev('owner', true)] })).toBe('owner_verified');
    expect(verificationOf({ state: 'verified', evidence: [ev('commit', false)] })).toBe('unavailable');
  });
  it('labels exist in both locales', () => {
    for (const v of ['crew_reported', 'pending', 'backend_verified', 'owner_verified', 'stale', 'invalidated', 'unavailable'] as const) {
      expect(verificationLabel(v, true)).toBeTruthy();
      expect(verificationLabel(v, false)).toBeTruthy();
    }
  });
});

describe('percentage honesty', () => {
  it('no steps means no percentage', () => {
    expect(percentText(emptyProgress('t'), true)).toBe('Progress cannot be measured yet');
  });
  it('is verified over defined steps and says so', () => {
    expect(percentText({ percent: 50, counts: { total: 4, verified: 2, claimed: 1, pending: 1 } }, true)).toBe('2/4 verified · 50%');
  });
});

describe('budget presentation', () => {
  it('remaining never goes negative and is exact only when everything was measured', () => {
    const b = budget({ charged: { executions: 5, requests: 0, tokens: 0, duration_s: 0, fallbacks: 0 } });
    expect(remaining(b).find((r) => r.key === 'executions')!.left).toBe(0);
    expect(budgetExact(budget())).toBe(true);
    expect(budgetExact(budget({ unmeasured_executions: 1 }))).toBe(false);
    expect(budgetExact(budget({ in_flight: 1 }))).toBe(false);
  });
});

describe('codes and tree summary', () => {
  it('known codes explain, unknown codes are shown verbatim, null is empty', () => {
    expect(codeText('REPO_CONFLICTS', true)).toContain('conflicts');
    expect(codeText('REPO_CONFLICTS', false)).toContain('konflik');
    expect(codeText('SOMETHING_NEW', true)).toBe('SOMETHING_NEW');
    expect(codeText(null, true)).toBe('');
  });
  it('tree summary is counts only', () => {
    expect(treeSummary(undefined, true)).toBe('No working tree recorded yet');
    expect(treeSummary({ identity: 'i', root_commit: null, branch: 'b', commit: 'c', detached: false, staged: 1, unstaged: 2, untracked: 3, conflicts: 0, fingerprint: 'f', truncated: false }, true)).toBe('1 staged · 2 unstaged · 3 untracked');
  });
  it('an unstarted Task is labelled, not invented', () => {
    expect(contLabel(null, true)).toBe('Not started');
    expect(contLabel('review_required', false)).toBe('Perlu tinjauan pemilik');
  });
});
