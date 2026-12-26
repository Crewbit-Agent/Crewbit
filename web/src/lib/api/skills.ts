// Skill Registry client (#184). Types come from the OpenAPI contract; errors keep the server's stable codes.
import { AuthApiError, apiRequest } from './auth';
import type { components } from './generated';

export type SkillSummary = components['schemas']['SkillSummary'];
export type SkillDetail = components['schemas']['SkillDetail'];
export type SkillList = components['schemas']['SkillList'];
export type SkillFields = components['schemas']['SkillFields'];
export type SkillCapabilities = components['schemas']['SkillCapabilities'];
export type SkillImportReview = components['schemas']['SkillImportReview'];
export type SkillImportRequest = components['schemas']['SkillImportRequest'];
export type SkillInstalled = components['schemas']['SkillInstalled'];
export type SkillFile = components['schemas']['SkillFile'];

export interface SkillQuery { q?: string; origin?: string; category?: string; enabled?: boolean }

const base = '/api/v1/skills';
const id = encodeURIComponent;

export function listSkills(q: SkillQuery = {}) {
  const p = new URLSearchParams();
  if (q.q?.trim()) p.set('q', q.q.trim());
  if (q.origin) p.set('origin', q.origin);
  if (q.category) p.set('category', q.category);
  if (q.enabled !== undefined) p.set('enabled', String(q.enabled));
  const qs = p.toString();
  return apiRequest<SkillList>(base + (qs ? '?' + qs : ''));
}
export const skillCapabilities = () => apiRequest<SkillCapabilities>(base + '/capabilities');
export const getSkill = (skill: string) => apiRequest<SkillDetail>(`${base}/${id(skill)}`);
export const createSkill = (f: SkillFields) => apiRequest<SkillSummary>(base, { method: 'POST', body: JSON.stringify(f) });
export const editSkill = (skill: string, f: SkillFields) => apiRequest<SkillSummary>(`${base}/${id(skill)}`, { method: 'PATCH', body: JSON.stringify(f) });
export const removeSkill = (skill: string) => apiRequest<void>(`${base}/${id(skill)}`, { method: 'DELETE' });
export const setSkillEnabled = (skill: string, enabled: boolean) => apiRequest<SkillSummary>(`${base}/${id(skill)}/enabled`, { method: 'POST', body: JSON.stringify({ enabled }) });
export const duplicateSkill = (skill: string, name?: string) => apiRequest<SkillSummary>(`${base}/${id(skill)}/duplicate`, { method: 'POST', body: JSON.stringify(name ? { name } : {}) });
export const skillFile = (skill: string, path: string) => apiRequest<SkillFile>(`${base}/${id(skill)}/files?path=${id(path)}`);
export const skillExportUrl = (skill: string) => `${base}/${id(skill)}/export`;
export const previewImport = (r: SkillImportRequest) => apiRequest<SkillImportReview>(`${base}/imports/preview`, { method: 'POST', body: JSON.stringify(r) });
export const confirmImport = (token: string, o: { category?: string; enabled?: boolean; replace?: boolean }) => apiRequest<SkillInstalled>(`${base}/imports/${id(token)}/confirm`, { method: 'POST', body: JSON.stringify(o) });
export const cancelImport = (token: string) => apiRequest<void>(`${base}/imports/${id(token)}`, { method: 'DELETE' });

/** First field-level problem code (for example `SKILL_NAME_TAKEN`) or the generic problem code. */
export function problemCode(e: unknown): { code: string; field: string; status: number; candidates: string[] } {
  if (e instanceof AuthApiError) {
    const fe = e.problem?.field_errors ?? [];
    const main = fe.find(f => f.code !== 'SKILL_CANDIDATE') ?? fe[0];
    return { code: main?.code ?? e.problem?.code ?? 'REQUEST_FAILED', field: main?.field ?? '', status: e.status, candidates: fe.filter(f => f.code === 'SKILL_CANDIDATE').map(f => f.message) };
  }
  return { code: 'NETWORK', field: '', status: 0, candidates: [] };
}
