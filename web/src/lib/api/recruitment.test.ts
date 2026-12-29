import { describe, expect, it } from 'vitest';
import { FIELD_CONTROL, messageOf, postFieldLabel, problemOf, requestIdOf, staleCodes, statusLabel, statusTone } from './recruitment';
import { AuthApiError } from './auth';
import { stashRecruitDraft, takeRecruitDraft, dropRecruitDraft, pendingRecruitDraft } from '../recruitDraft';

// Every code the approval, update and decision endpoints can return must have its own EN and ID text (no generic fallback).
const BACKEND_CODES = ['ENGINE_REQUIRED', 'CONFIRMATION_REQUIRED', 'CONFIG_NOT_APPLIED', 'RECRUITMENT_REVISION_CONFLICT', 'RECRUITMENT_NOT_PENDING', 'RECRUITMENT_NOT_FOUND',
  'RECRUITMENT_POLICY_REVOKED', 'RECRUITER_UNAVAILABLE', 'CREW_LIMIT_REACHED', 'RECRUIT_DEPTH_EXCEEDED', 'DUPLICATE_CREW_MEMBER', 'DUPLICATE_RESPONSIBILITIES', 'DUPLICATE_REQUEST',
  'MANAGER_OUT_OF_SCOPE', 'SKILL_NOT_FOUND', 'CREW_ENGINE_UNAVAILABLE', 'CREW_ENGINE_INVALID', 'CREW_BRAIN_UNAVAILABLE', 'CREW_BRAIN_INVALID', 'CREW_ENGINE_BRAIN_INCOMPATIBLE',
  'CREW_MODEL_UNKNOWN', 'CREW_MODEL_REQUIRED', 'CREW_FALLBACK_BRAIN_REQUIRED', 'CREW_FALLBACK_MODEL_REQUIRED', 'CREW_FALLBACK_NEEDS_PRIMARY', 'CREW_FALLBACK_IDENTICAL',
  'CREW_REPORT_CHANNEL_INVALID', 'CREW_REPORT_CHANNEL_UNAVAILABLE', 'CREW_MANAGER_INVALID', 'CREW_NAME_REQUIRED', 'CREW_RESPONSIBILITIES_REQUIRED', 'FIELD_LENGTH',
  'FIELD_CONTROL_CHARACTER', 'FIELD_CONTAINS_CREDENTIAL', 'TOO_MANY_ITEMS', 'UNAUTHENTICATED', 'CSRF_FAILURE', 'NETWORK'];

describe('recruitment client', () => {
  it('extracts only the persisted request id from a notification entity', () => {
    expect(requestIdOf('recruitment:rcr_abc')).toBe('rcr_abc');
    expect(requestIdOf('task:t1:blocked')).toBe('');
    expect(requestIdOf(null)).toBe('');
    expect(requestIdOf('')).toBe('');
  });
  it('has distinct, non-generic EN and ID text for every backend code', () => {
    for (const c of BACKEND_CODES) {
      const en = messageOf(c, true), id = messageOf(c, false);
      expect(en, c).not.toContain('could not be completed');
      expect(id, c).not.toContain('tidak dapat diselesaikan');
      expect(en).not.toBe(id);
    }
  });
  it('shows an unknown code verbatim instead of hiding or inventing it', () => {
    expect(messageOf('SOMETHING_NEW', true)).toContain('SOMETHING_NEW');
    expect(messageOf('SOMETHING_NEW', false)).toContain('SOMETHING_NEW');
  });
  it('labels every status and never shows a decided request as pending', () => {
    expect(statusLabel('pending', true)).toBe('Awaiting your decision');
    expect(statusLabel('approved', false)).toBe('Disetujui');
    expect(statusLabel('rejected', true)).toBe('Rejected');
    expect(statusLabel('cancelled', true)).toBe('Cancelled');
    expect(statusTone('approved')).toBe('success');
    expect(statusTone('rejected')).toBe('danger');
    expect(statusTone('weird')).toBe('neutral');
  });
  it('treats a stale revision, an already-decided or missing request as "reload before deciding again"', () => {
    for (const c of ['RECRUITMENT_REVISION_CONFLICT', 'RECRUITMENT_NOT_PENDING', 'RECRUITMENT_NOT_FOUND']) expect(staleCodes.has(c)).toBe(true);
    for (const c of ['ENGINE_REQUIRED', 'CONFIG_NOT_APPLIED', 'RECRUITMENT_POLICY_REVOKED']) expect(staleCodes.has(c)).toBe(false);
  });
  it('maps every owner-configurable backend field to a form control', () => {
    for (const f of ['engine_integration_id', 'brain_integration_id', 'brain_model', 'fallback_brain_integration_id', 'fallback_model', 'manager_id', 'report_channel_integration_id', 'skill_ids', 'name', 'responsibilities']) {
      expect(FIELD_CONTROL[f], f).toBeTruthy();
    }
  });
  it('names the settings that are configured after approval, never as already applied', () => {
    expect(postFieldLabel('working_schedule', true)).toBe('Working schedule');
    expect(postFieldLabel('operating_mode', false)).toBe('Mode operasi');
    expect(postFieldLabel('unknown_field', true)).toBe('unknown_field');
  });
  it('reads the stable code and field of a problem response', () => {
    const e = new AuthApiError(409, { code: 'CONFLICT', field_errors: [{ field: 'request', code: 'RECRUITMENT_REVISION_CONFLICT', message: 'x' }] } as never);
    expect(problemOf(e)).toEqual({ code: 'RECRUITMENT_REVISION_CONFLICT', field: 'request', status: 409 });
    expect(problemOf(new Error('boom'))).toEqual({ code: 'NETWORK', field: '', status: 0 });
  });
});

describe('recruitment review draft', () => {
  const d = { requestId: 'r1', revision: 3, fields: { engine: '' }, skills: ['s'], tools: [], knowledge: [], grants: { recruit: false, knowledge_write: false, skill_write: false, report: false } };
  it('is kept in memory only, returned once and only for the same request and revision', () => {
    stashRecruitDraft(d);
    expect(pendingRecruitDraft()).toBe('r1');
    expect(takeRecruitDraft('r1', 4)).toBeUndefined(); // newer revision: the draft is discarded, never applied over newer data
    stashRecruitDraft(d);
    expect(takeRecruitDraft('other', 3)).toBeUndefined();
    stashRecruitDraft(d);
    expect(takeRecruitDraft('r1', 3)?.skills).toEqual(['s']);
    expect(takeRecruitDraft('r1', 3)).toBeUndefined();
  });
  it('can be dropped', () => { stashRecruitDraft(d); dropRecruitDraft(); expect(pendingRecruitDraft()).toBeUndefined(); });
});
