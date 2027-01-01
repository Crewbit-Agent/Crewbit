import type { components } from './generated';

type Problem = components['schemas']['Problem'];
type AuthStatus = components['schemas']['AuthStatus'];
export type Project = components['schemas']['Project'];
export type AgentRegistry = components['schemas']['AgentRegistry'];
export type Integration = components['schemas']['Integration'];
export type PrdDocument = components['schemas']['PrdDocument'];
export type PrdVersion = components['schemas']['PrdVersion'];
export type WikiItem = components['schemas']['WikiItem'];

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
  if (response.status === 204) return undefined as T;
  return (await response.json()) as T;
}

/** Shared request helper (session cookie, CSRF, problem+json errors) for feature API modules. */
export const apiRequest = request;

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

export async function createProject(input: { name: string; slug: string; description?: string; output_locale?: string }): Promise<Project> {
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
export type IntegrationKind = components['schemas']['IntegrationKind'];
export type IntegrationList = components['schemas']['IntegrationList'];
export type IntegrationConfig = Record<string, unknown>;
export type IntegrationAction = 'connect' | 'test' | 'reconnect' | 'disable';
export async function listIntegrations(): Promise<IntegrationList> {
  return request<IntegrationList>('/api/v1/integrations');
}
const igPath = (id: string, tail = '') => `/api/v1/integrations/${encodeURIComponent(id)}${tail}`;
export async function getIntegration(id: string): Promise<Integration> {
  return request<Integration>(igPath(id));
}
export async function integrationAction(id: string, action: IntegrationAction): Promise<Integration> {
  return request<Integration>(igPath(id, `/${action}`), { method: 'POST' });
}
export async function createIntegration(input: { kind: string; name?: string; config?: IntegrationConfig; secret?: string }): Promise<Integration> {
  return request<Integration>('/api/v1/integrations', { method: 'POST', body: JSON.stringify(input) });
}
export async function updateIntegration(id: string, input: { name?: string; config?: IntegrationConfig; config_revision: number }): Promise<Integration> {
  return request<Integration>(igPath(id), { method: 'PATCH', body: JSON.stringify(input) });
}
export async function searchIntegrationModels(id: string, q: string): Promise<{ models: string[]; matches: number; total: number; truncated: boolean }> {
  return request<{ models: string[]; matches: number; total: number; truncated: boolean }>(igPath(id, `/models?q=${encodeURIComponent(q)}&limit=50`));
}
export async function deleteIntegration(id: string): Promise<void> {
  await request<void>(igPath(id), { method: 'DELETE' });
}
export async function rotateIntegrationSecret(id: string, secret: string, secretVersion?: number): Promise<Integration> {
  return request<Integration>(igPath(id, '/rotate-secret'), {
    method: 'POST', body: JSON.stringify(secretVersion === undefined ? { secret } : { secret, secret_version: secretVersion }),
  });
}
export async function verifyIntegrationExecution(id: string): Promise<Integration> {
  return request<Integration>(igPath(id, '/verify-execution'), { method: 'POST', body: JSON.stringify({ confirm: true }) });
}
export async function sendIntegrationTest(id: string): Promise<Integration> {
  return request<Integration>(igPath(id, '/send-test'), { method: 'POST', body: JSON.stringify({ confirm: true }) });
}
export async function verifyIntegrationInference(id: string, input: { model?: string; stream?: boolean } = {}): Promise<Integration> {
  return request<Integration>(igPath(id, '/verify-inference'), { method: 'POST', body: JSON.stringify({ confirm: true, ...input }) });
}
export type McpToolResult = { tool: string; result: { is_error: boolean; content: Array<{ type: string; text?: string }> } };
export async function callIntegrationTool(id: string, tool: string, args: Record<string, unknown> = {}): Promise<McpToolResult> {
  return request<McpToolResult>(igPath(id, '/tools/call'), { method: 'POST', body: JSON.stringify({ confirm: true, tool, arguments: args }) });
}
export type VaultSyncReport = { scanned: number; added: number; updated: number; unchanged: number; removed: number; skipped_large: number; skipped_unreadable: number; truncated: boolean; at: number };
export async function syncIntegrationVault(id: string): Promise<VaultSyncReport> {
  return request<VaultSyncReport>(igPath(id, '/vault/sync'), { method: 'POST', body: JSON.stringify({ confirm: true }) });
}
export type VaultNoteHit = { id: string; title: string; path: string; updated_at: number };
export async function searchIntegrationVault(id: string, q: string): Promise<{ notes: VaultNoteHit[] }> {
  return request<{ notes: VaultNoteHit[] }>(igPath(id, `/vault/notes${q.trim() ? `?q=${encodeURIComponent(q.trim())}` : ''}`));
}
export async function readGithubResource(id: string, resource: string): Promise<Record<string, unknown[]>> {
  return request<Record<string, unknown[]>>(igPath(id, `/github/${encodeURIComponent(resource)}`));
}
export async function writeGithubResource(id: string, resource: string, fields: Record<string, unknown>): Promise<Record<string, unknown>> {
  return request<Record<string, unknown>>(igPath(id, `/github/${encodeURIComponent(resource)}`), { method: 'POST', body: JSON.stringify({ confirm: true, ...fields }) });
}
export type Alert = components['schemas']['Alert'];
export async function listAlerts(): Promise<{ notifications: Alert[]; unread: number }> {
  return request<{ notifications: Alert[]; unread: number }>('/api/v1/alerts?limit=20');
}
/** One bounded page of the notification records (Notification modal). `limit` is clamped by the server to 100. */
export async function listAlertsPage(o: { state: 'unread' | 'read'; offset?: number; limit?: number }): Promise<{ notifications: Alert[]; unread: number }> {
  const q = new URLSearchParams({ limit: String(o.limit ?? 21), offset: String(o.offset ?? 0) });
  q.set(o.state === 'unread' ? 'unread' : 'read', 'true');
  return request<{ notifications: Alert[]; unread: number }>('/api/v1/alerts?' + q.toString());
}
export async function markAlertsRead(input: { ids?: string[]; all?: boolean; read?: boolean }): Promise<{ changed: number; unread: number }> {
  return request<{ changed: number; unread: number }>('/api/v1/alerts/read', { method: 'POST', body: JSON.stringify(input) });
}
export type IntegrationEvent = { v: number; seq: number; ts: number; entity_id: string; payload: { kind: string; enabled: boolean; status: string; error_code: string | null; revision: number } };
/** Server-sent status changes (no polling). Returns a function that closes the stream; the browser reconnects with Last-Event-ID on its own. */
export function subscribeIntegrationEvents(onEvent: (e: IntegrationEvent) => void): () => void {
  if (typeof EventSource === 'undefined') return () => {};
  const source = new EventSource('/api/v1/events?topics=integration.state');
  source.addEventListener('integration.state', (m) => {
    try { onEvent(JSON.parse((m as MessageEvent<string>).data) as IntegrationEvent); } catch { /* malformed frame: ignore */ }
  });
  return () => source.close();
}
export async function deleteIntegrationSecret(id: string): Promise<Integration> {
  return request<Integration>(igPath(id, '/secret'), { method: 'DELETE' });
}
export async function getPrd(projectId: string): Promise<PrdDocument> { return request<PrdDocument>(`/api/v1/projects/${encodeURIComponent(projectId)}/prd`); }
export async function listPrdVersions(projectId: string): Promise<PrdVersion[]> { return request<PrdVersion[]>(`/api/v1/projects/${encodeURIComponent(projectId)}/prd/versions`); }
export async function listWiki(projectId: string): Promise<WikiItem[]> { return request<WikiItem[]>(`/api/v1/projects/${encodeURIComponent(projectId)}/wiki`); }

export type Milestone = components['schemas']['Milestone'];
export type RoadmapTask = components['schemas']['RoadmapTask'];
export type TaskDependency = components['schemas']['TaskDependency'];
export type DraftEdit = components['schemas']['DraftEdit'];

export function editRoadmapTask(projectId:string, taskId:string, input:DraftEdit) {
  return request<RoadmapTask>(`/api/v1/projects/${encodeURIComponent(projectId)}/tasks/${encodeURIComponent(taskId)}`, {
    method:'PUT', body:JSON.stringify(input)
  });
}

export function taskDependencies(projectId:string, taskId:string) {
  return request<components['schemas']['TaskDependency'][]>(`/api/v1/projects/${encodeURIComponent(projectId)}/tasks/${encodeURIComponent(taskId)}/dependencies`);
}

export function createRoadmapTask(projectId: string, input: components['schemas']['TaskInput']) {
  return request<RoadmapTask>(`/api/v1/projects/${encodeURIComponent(projectId)}/tasks`, {
    method: 'POST', body: JSON.stringify(input)
  });
}

export async function listRoadmapTasks(projectId: string, lane?: string): Promise<RoadmapTask[]> {
  const suffix = lane ? `?lane=${encodeURIComponent(lane)}` : '';
  return request<RoadmapTask[]>(`/api/v1/projects/${encodeURIComponent(projectId)}/tasks${suffix}`);
}
export async function listMilestones(projectId: string): Promise<Milestone[]> {
  return request<Milestone[]>(`/api/v1/projects/${encodeURIComponent(projectId)}/roadmap/milestones`);
}

export type ScmConnection = components['schemas']['ScmConnection'];
export type AttributionPreferences = components['schemas']['AttributionPreferences'];
export type ScmPullRequest = components['schemas']['ScmPullRequest'];
export async function getScmConnection(projectId: string): Promise<ScmConnection | null> { return request<ScmConnection | null>(`/api/v1/projects/${encodeURIComponent(projectId)}/scm`); }
export async function getAttributionPreferences(projectId: string): Promise<AttributionPreferences> { return request<AttributionPreferences>(`/api/v1/projects/${encodeURIComponent(projectId)}/scm/attribution`); }

export type PrototypePage = components['schemas']['PrototypePage'];
export type PrototypeDraft = components['schemas']['PrototypeDraft'];
export type PrototypeVersion = components['schemas']['PrototypeVersion'];
export async function listPrototypePages(projectId: string): Promise<PrototypePage[]> { return request<PrototypePage[]>(`/api/v1/projects/${encodeURIComponent(projectId)}/prototypes`); }
export async function getPrototypeDraft(projectId: string, pageId: string): Promise<PrototypeDraft> { return request<PrototypeDraft>(`/api/v1/projects/${encodeURIComponent(projectId)}/prototypes/${encodeURIComponent(pageId)}/draft`); }

export async function updatePrototypeDraft(projectId: string, pageId: string, baseRevision: number, tree: unknown): Promise<PrototypeDraft> { return request<PrototypeDraft>(`/api/v1/projects/${encodeURIComponent(projectId)}/prototypes/${encodeURIComponent(pageId)}/draft`, { method: 'PATCH', body: JSON.stringify({ base_revision: baseRevision, tree }) }); }
export async function listPrototypeVersions(projectId: string, pageId: string): Promise<PrototypeVersion[]> { return request<PrototypeVersion[]>(`/api/v1/projects/${encodeURIComponent(projectId)}/prototypes/${encodeURIComponent(pageId)}/versions`); }

export type TaskHistory = components['schemas']['TaskHistory'];
export function taskHistory(projectId:string, taskId:string) {
  return request<TaskHistory>(`/api/v1/projects/${encodeURIComponent(projectId)}/tasks/${encodeURIComponent(taskId)}/history`);
}

export function writePrd(projectId:string, command:
  | {action:'versions'; body:components['schemas']['PrdVersionRequest']}
  | {action:'approve'; body:components['schemas']['PrdApproveRequest']}
  | {action:'convert'; body:components['schemas']['PrdConvertRequest']}) {
  return request<PrdVersion>(`/api/v1/projects/${encodeURIComponent(projectId)}/prd/${command.action}`, {
    method:'POST',body:JSON.stringify(command.body)
  });
}

export type Plan = components['schemas']['RoadmapPlan'];
export type Phase = components['schemas']['PlanPhase'];
export type PlanChange = components['schemas']['PlanChange'];
export function canWritePlan() { return !!csrfToken; }
export function roadmap(project:string, change?:PlanChange) {
  return request<Plan>('/api/v1/projects/'+encodeURIComponent(project)+'/roadmap',
    change ? {method:'PATCH',body:JSON.stringify(change)} : {});
}

export function createPrototype(project:string,title:string,slug:string) {
  return request<PrototypeDraft>('/api/v1/projects/'+encodeURIComponent(project)+'/prototypes',{
    method:'POST',body:JSON.stringify({title,slug,tree:{type:'page',children:[]}})
  });
}
export function snapshotPrototype(project:string,page:string,revision:number) {
  return request<PrototypeVersion>('/api/v1/projects/'+encodeURIComponent(project)+'/prototypes/'+encodeURIComponent(page)+'/versions',{
    method:'POST',body:JSON.stringify({base_revision:revision})
  });
}
export function hasSessionToken(){return !!csrfToken;}

export type WikiVersion=components['schemas']['KnowledgeVersion'];
function wikiPath(project:string){return '/api/v1/projects/'+encodeURIComponent(project)+'/wiki';}
export function wikiVersions(project:string,id:string){
  return request<WikiVersion[]>(wikiPath(project)+'/'+encodeURIComponent(id)+'/versions');
}
export function wikiSearch(project:string,q:string){
  return request<components['schemas']['WikiSearchHit'][]>(wikiPath(project)+'/search?q='+encodeURIComponent(q));
}
export async function saveWiki(project:string,title:string,markdown:string,base?:WikiVersion){
  const body=JSON.stringify({title,markdown});
  if(base)return request<WikiVersion>(wikiPath(project)+'/'+encodeURIComponent(base.note_id)+'/versions',{
    method:'POST',headers:{'If-Match':JSON.stringify(base.id)},body
  });
  return (await request<components['schemas']['WikiResponse']>(wikiPath(project),{method:'POST',body})).version;
}

export type ScmRequest = components['schemas']['ScmPullRequest'];
export function recentRequests(projectId:string){
  return request<ScmRequest[]>('/api/v1/projects/'+encodeURIComponent(projectId)+'/scm/pull-requests');
}

export type DeliveryObservation = components['schemas']['DeliveryObservation'];
export function deliveryHistory(projectId:string,ci:boolean){
  return request<DeliveryObservation[]>('/api/v1/projects/'+encodeURIComponent(projectId)+(ci?'/ci/runs':'/releases'));
}

function libraryPath(scope:string,path:string,q=''){
  const params=new URLSearchParams();
  if(scope)params.set('project_id',scope);
  if(q)params.set('q',q);
  return '/api/v1/knowledge/'+path+(params.size?'?'+params:'');
}
export function libraryNotes(scope:string,q:string){
  return request<WikiItem[]>(libraryPath(scope,q?'search':'notes',q));
}
export function noteVersions(scope:string,id:string){
  return request<WikiVersion[]>(libraryPath(scope,'notes/'+encodeURIComponent(id)+'/versions'));
}
export function saveNote(scope:string,title:string,markdown:string,base?:WikiVersion,restore?:string){
  const path=base?'notes/'+encodeURIComponent(base.note_id)+(restore?'/restore':'/draft'):'notes';
  const body=base?{base_version_id:base.id,...(restore?{version_id:restore}:{markdown})}:{title,markdown};
  return request<WikiVersion>(libraryPath(scope,path),{method:base&&!restore?'PATCH':'POST',body:JSON.stringify(body)});
}

export type TemplateItem=components['schemas']['TemplateItem'];
export type TemplateVersion=components['schemas']['TemplateVersion'];
export type ArchiveSummary=components['schemas']['ArchiveSummary'];
const templates='/api/v1/templates';
export const listTemplates=()=>request<TemplateItem[]>(templates);
export const projectHistory=()=>request<ArchiveSummary[]>('/api/v1/history');
export const templateVersions=(id:string)=>request<TemplateVersion[]>(templates+'/'+encodeURIComponent(id)+'/versions');
export const pinTemplate=(item:TemplateItem)=>request<TemplateItem>(templates+'/'+encodeURIComponent(item.id)+'/pin',{
  method:'POST',body:JSON.stringify({row_version:item.row_version,pinned:!item.pinned})
});
export function saveTemplate(title:string,category:string,markdown:string,item?:TemplateItem){
  return request<TemplateItem>(templates+(item?'/'+encodeURIComponent(item.id):''),{
    method:item?'PATCH':'POST',body:JSON.stringify(item?{title,markdown,row_version:item.row_version}:{title,markdown,category})
  });
}

export type AutomationKind='agents'|'skills'|'workflows';
export type AutomationSummary=components['schemas']['AutomationSummary'];
export type AutomationRevision=components['schemas']['AutomationRevision'];
export const automationList=(kind:AutomationKind)=>request<AutomationSummary[]>('/api/v1/'+kind);
export const automationVersions=(kind:AutomationKind,id:string)=>
  request<AutomationRevision[]>('/api/v1/'+kind+'/'+encodeURIComponent(id)+'/versions');
export function saveAutomation(kind:AutomationKind,input:components['schemas']['AutomationCreate'],base?:AutomationSummary){
  return request<AutomationSummary>('/api/v1/'+kind+(base?'/'+encodeURIComponent(base.id):''),{
    method:base?'PATCH':'POST',body:JSON.stringify(base?{...input,row_version:base.row_version}:input)
  });
}

export type RecoverySignal=components['schemas']['RecoverySignal'];
export const recoverySignals=()=>request<RecoverySignal[]>('/api/v1/recovery/incidents');

export type UsageTotal = components['schemas']['UsageTotal'];
const byCrew = (crew: string) => (crew ? '?crew=' + encodeURIComponent(crew) : '');
export const projectUsage = (id: string, crew = '') =>
  request<UsageTotal[]>(`/api/v1/projects/${encodeURIComponent(id)}/usage/summary${byCrew(crew)}`);
export type CrewRef = components['schemas']['CrewRef'];
export const projectCrew = (id: string) =>
  request<CrewRef[]>(`/api/v1/projects/${encodeURIComponent(id)}/usage/crew`);

export type ExecutionLog = components['schemas']['ExecutionLog'];
export type ResourceSnapshot = components['schemas']['ResourceSnapshot'];
export const executionLogs = (id:string,crew='') =>
  request<ExecutionLog[]>('/api/v1/projects/'+encodeURIComponent(id)+'/logs'+byCrew(crew));
export const resourceSnapshot = () => request<ResourceSnapshot>('/api/v1/resources/current');

export type Appearance = components['schemas']['Appearance'];
export type Notice = components['schemas']['Notice'];
export type NoticeChange = components['schemas']['NoticeChange'];
export const getAppearance = () => request<Appearance|null>('/api/v1/settings/appearance');
export const saveAppearance = (value:Appearance) =>
  request<Appearance>('/api/v1/settings/appearance',{method:'PATCH',body:JSON.stringify(value)});
export const getInbox = () => request<Notice[]>('/api/v1/notifications');
export const changeNotice = (change:NoticeChange) =>
  request<boolean>('/api/v1/notifications',{method:'PATCH',body:JSON.stringify(change)});
