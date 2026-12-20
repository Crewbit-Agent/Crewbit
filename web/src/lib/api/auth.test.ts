import { afterEach, describe, expect, it, vi } from 'vitest';
import { AuthApiError, clearAuthMemory, login, logout } from './auth';

afterEach(() => { vi.restoreAllMocks(); clearAuthMemory(); });

describe('auth API client', () => {
  it('sends credentials and keeps the CSRF token in memory', async () => {
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockResolvedValueOnce(new Response(JSON.stringify({ csrf_token: 'csrf-1' }), { status: 200 }));
    await login('a secure passphrase');
    expect(fetchMock).toHaveBeenCalledWith('/api/v1/auth/login', expect.objectContaining({ credentials: 'include', method: 'POST' }));
    const request = (fetchMock.mock.calls[0]?.[1] ?? {}) as RequestInit;
    expect(new Headers(request.headers).get('X-CSRF-Token')).toBeNull();
    expect(globalThis.localStorage).toBeUndefined();
  });

  it('adds the CSRF header to logout and maps problem JSON', async () => {
    vi.spyOn(globalThis, 'fetch')
      .mockResolvedValueOnce(new Response(JSON.stringify({ csrf_token: 'csrf-2' }), { status: 200 }))
      .mockResolvedValueOnce(new Response(JSON.stringify({ code: 'CSRF_FAILURE', message: 'bad', request_id: 'r', retryable: false }), { status: 403, headers: { 'content-type': 'application/problem+json' } }));
    await login('passphrase');
    let failure: AuthApiError | undefined;
    try { await logout(); } catch (error) { failure = error as AuthApiError; }
    expect(failure).toBeInstanceOf(AuthApiError);
    if (!failure) throw new Error('expected auth error');
    expect(failure.status).toBe(403);
    expect(failure.problem?.code).toBe('CSRF_FAILURE');
    const request = (vi.mocked(globalThis.fetch).mock.calls[1]?.[1] ?? {}) as RequestInit;
    expect(new Headers(request.headers).get('X-CSRF-Token')).toBe('csrf-2');
  });
});
