import { describe, expect, it } from 'vitest';
import { AuthApiError } from '../api/auth';
import { problemCode } from '../api/skills';
import { categoryLabel, formatBytes, originLabel, skillMessage, slugify, toBase64, warningText } from './skills';

describe('skill helpers', () => {
  it('derives identifiers like the server', () => {
    expect(slugify('Git & GitHub Workflow')).toBe('git-github-workflow');
    expect(slugify('  --Hello__World--  ')).toBe('hello-world');
    expect(slugify('***')).toBe('');
    expect(slugify('a'.repeat(80))).toHaveLength(64);
  });
  it('localises every server problem code the UI can show', () => {
    for (const code of ['SKILL_NAME_RESERVED', 'SKILL_PROTECTED', 'UNSAFE_PATH', 'PATH_NOT_ALLOWED', 'FRONTMATTER_MISSING', 'ENDPOINT_BLOCKED']) {
      expect(skillMessage(code, true)).not.toBe(skillMessage('UNKNOWN_CODE', true));
      expect(skillMessage(code, false)).not.toBe(skillMessage(code, true));
    }
    expect(skillMessage('TLS_CERTIFICATE_INVALID', true)).toContain('securely');
    expect(warningText('contains_scripts', true)).toContain('never runs them automatically');
    expect(warningText('nonexistent', true)).toBe('nonexistent');
  });
  it('labels', () => {
    expect(categoryLabel('security', false)).toBe('Keamanan');
    expect(categoryLabel('data', true)).toBe('Data');
    expect(originLabel('builtin', false)).toBe('Bawaan');
    expect(formatBytes(2048)).toBe('2.0 KiB');
    expect(toBase64(new TextEncoder().encode('hello'))).toBe('aGVsbG8=');
  });
  it('extracts stable problem codes and candidates', () => {
    const err = new AuthApiError(404, { code: 'NOT_FOUND', message: '', request_id: 'r', retryable: false, field_errors: [
      { field: 'source', code: 'SKILL_MD_MISSING', message: '' }, { field: 'candidate', code: 'SKILL_CANDIDATE', message: 'https://github.com/o/r/tree/x/skills/a' }] });
    expect(problemCode(err)).toEqual({ code: 'SKILL_MD_MISSING', field: 'source', status: 404, candidates: ['https://github.com/o/r/tree/x/skills/a'] });
    expect(problemCode(new Error('x')).code).toBe('NETWORK');
  });
});
