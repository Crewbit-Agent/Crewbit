import type { components } from './generated';

type Problem = components['schemas']['Problem'];
type AuthStatus = components['schemas']['AuthStatus'];
export type Project = components['schemas']['Project'];
export type AgentRegistry = components['schemas']['AgentRegistry'];

export class AuthApiError extends Error {
  readonly status: number;
  readonly problem?: Problem;

  constructor(status: number, problem?: Problem) {
    super(problem?.message ?? `Request failed (${status})`);
    this.name = 'AuthApiError';
    this.status = status;
    this.problem = problem;
  }
}

let csrfToken: string | undefined;

async function request<T>(path: string, init: RequestInit = {}): Promise<T> {
  const headers = new Headers(init.headers);
  headers.set('Accept', 'application/json');
  if (init.body) headers.set('Content-Type', 'application/json');
  if (csrfToken) headers.set('X-CSRF-Token', csrfToken);
  const response = await fetch(path, { ...init, headers, credentials: 'include' });
  if (!response.ok) {
    let problem: Problem | undefined;
    try {
      problem = (await response.json()) as Problem;
    } catch {
      // Keep the status when a proxy returns a non-JSON error.
    }
    if (response.status === 401 || response.status === 403) csrfToken = undefined;
    throw new AuthApiError(response.status, problem);
  }
  return (await response.json()) as T;
}

export async function getAuthStatus(): Promise<AuthStatus> {
  return request<AuthStatus>('/api/v1/auth/status');
}

export async function login(password: string): Promise<void> {
  const result = await request<components['schemas']['CsrfToken']>('/api/v1/auth/login', {
    method: 'POST', body: JSON.stringify({ password }),
  });
  csrfToken = result.csrf_token;
}

export async function setup(password: string): Promise<void> {
  const result = await request<components['schemas']['CsrfToken']>('/api/v1/auth/setup', {
    method: 'POST', body: JSON.stringify({ password }),
  });
  csrfToken = result.csrf_token;
}

export async function logout(): Promise<void> {
  await request<components['schemas']['OkStatus']>('/api/v1/auth/logout', { method: 'POST' });
  csrfToken = undefined;
}

export async function changePassword(currentPassword: string, newPassword: string): Promise<void> {
  await request<components['schemas']['OkStatus']>('/api/v1/auth/change-password', {
    method: 'POST', body: JSON.stringify({ current_password: currentPassword, new_password: newPassword }),
  });
  csrfToken = undefined;
}

export function clearAuthMemory(): void {
  csrfToken = undefined;
}

export async function listProjects(): Promise<Project[]> {
  const result = await request<components['schemas']['ProjectList']>('/api/v1/projects');
  return result.items;
}

export async function createProject(input: { name: string; slug: string; description?: string }): Promise<Project> {
  return request<Project>('/api/v1/projects', { method: 'POST', body: JSON.stringify(input) });
}

export async function archiveProject(project: Project): Promise<Project> {
  return request<Project>(`/api/v1/projects/${encodeURIComponent(project.id)}/archive`, {
    method: 'POST', body: JSON.stringify({ row_version: project.row_version }),
  });
}

export async function listAgentAdapters(): Promise<AgentRegistry> {
  return request<AgentRegistry>('/api/v1/agent-adapters');
}
