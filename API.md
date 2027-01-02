# Crewbit — API, SSE & MCP Contract
Contract revision 1.3 (API major version 1 unchanged); define machine-readable OpenAPI schemas during T01 and check TS contract in CI. All endpoints under /api/v1 unless specified. REST JSON UTF-8, opaque ids, ISO-8601 UTC response timestamps, stable enum codes. Server chooses authorization; frontend cannot confer privileges.

## Common conventions
Unauthenticated 401; forbidden 403; missing 404 (no scope leaks); invalid 422; conflict 409; If-Match stale 412; rate-limit 429 Retry-After; too-large 413; dependency unavailable 503; async 202 with operation ID/status URL. Problem JSON {code,message,request_id,field_errors?,retryable,retry_after_ms?}; UI localizes code and shows safe message. No stack traces/tokens. GET list cursor opaque, limit default 25 max 100, query/filter/sort allowlisted, {items,next_cursor,total?}; no arbitrary SQL/sort. Mutations flow through services, auth + CSRF for browser, scoped bearer identity for agents. Idempotency-Key for creates, dispatch, retries, external mutating actions; same key+same body returns prior result, different body 409. If-Match with version for updates/approval; response ETag. 202 for GitHub/LLM/workflow long jobs, GET /operations/:id; SSE progress. Authenticated downloads scoped, Content-Disposition attachment. DTO input rejects unknown dangerous fields, limits all strings/collections, validated schemas.

### Implemented foundation contract (T01 only)

[`contracts/openapi.json`](contracts/openapi.json) describes the implemented
surface, not the planned route catalog below. `GET /healthz` returns exactly
`{"status":"ok"}` as `application/json`; `HEAD /healthz` has the same headers
without a body. It proves process liveness only. Unknown `/api`, `/api/` and
`/api/*` return 404 `application/problem+json` with `NOT_FOUND`; unsupported
methods on `/healthz` return 405 with `METHOD_NOT_ALLOWED`. `/readyz` is not yet
implemented and returns 404, never SPA HTML. Malformed-request code
`INVALID_REQUEST` maps to 400; domain validation (422) is reserved for later tasks.

Every response has `X-Request-Id`: preserve a supplied 1–64-character ASCII
alphanumeric/`-_.` ID, otherwise generate a UUID. Problem `request_id` matches
that header. No version, host, configuration, database or provider details are
exposed by health. Rust router/serialization tests validate the wire responses
against these schemas; generated TypeScript is checked byte-for-byte for drift.
No product/auth/readiness/SSE/MCP contract is claimed implemented by T01.

## Route catalog (minimum)
Notation GET/POST/PATCH/DELETE; actions explicit POST. Project paths P=/projects/:pid; all nested IDs scoped. API versioned resource, not one generic command endpoint.

| Module | Endpoints / semantics |
|---|---|
| Auth | GET /auth/status; POST /auth/login, /auth/logout, /auth/change-password; bootstrap on private local admin endpoint/CLI only; GET /auth/csrf for valid session |
| Overview | GET /overview?project_id=&range=; derived counts/activity/attention incl stale flags |
| Projects | GET/POST /projects; GET/PATCH P; POST P/archive, /restore, /duplicate, /retry-provision, /delete-confirm; persist local project and operation first; verify repo policy before coding dispatch |
| PRD | GET/POST P/documents; GET/PATCH P/documents/:id/draft; POST /generate, /revise-section, /approve, /restore under doc; GET /versions, /versions/:vid, /compare, /export; generation async |
| Prototype | GET/POST P/prototypes; GET/PATCH /:id/draft with ETag; POST /:id/validate-code, /ai-proposals, /apply-proposal, /approve, /restore; GET /:id/versions, /compare, /export; POST /:id/assets; DELETE /:id/assets/:aid; GET/POST /:id/comments; PATCH /:id/comments/:cid; POST /:id/comments/:cid/create-revision-task |
| Kanban/tasks | GET/POST P/tasks; GET/PATCH P/tasks/:id; POST /assign,/dispatch,/pause,/resume,/cancel,/retry,/revisions,/reassign,/retry-provision; GET /acceptance,/runs; lane/status server-owned |
| Roadmap | GET/PATCH P/roadmap; POST /generate,/publish; CRUD /milestones, /dependencies with cycle validation |
| Wiki | GET/POST P/wiki; PATCH /:id/draft; POST /verify,/approve,/restore; GET /:id/versions,/export; search q |
| Repository | GET P/repository, /tree?ref=&path=, /blob?ref=&path=; POST /connect,/sync,/verify-policy; GET /attribution,/contributors,/attribution/preferences; PATCH /attribution/preferences; POST /attribution/revalidate,/contributors/observe |
| Issues | GET P/issues, /:id; POST /:id/sync; issue creation flows through task provisioning after GitHub configured (no orphan issue creation) |
| Branches | GET P/branches, /:id; POST /:id/reconcile; creation automatic within task provision |
| Pull requests | GET P/pull-requests, /:id,/diff,/checks; POST /:id/comments,/request-revision,/approve,/request-merge; owner-authorized merge action separate if supported; no target override |
| CI/CD | GET P/ci/runs, /:id, /:id/logs; POST /:id/retry (scoped workflow/head; separate explicit owner-authorized capability, otherwise manual) |
| Releases | GET/POST P/releases; GET /:id; POST /:id/prepare,/approve,/record-external-release; no automation/agent main PR creation, merge or publish; GET /:id/attribution |
| Templates | GET/POST /templates; GET/PATCH/DELETE /:id (deprecate if referenced); GET /versions; POST /:id/validate,/apply,/create-project,/pin,/deprecate |
| Knowledge | GET/POST /knowledge/notes; GET/PATCH /:id/draft; POST /:id/validate,/sync,/resolve-conflict,/restore; GET /:id/versions; GET /knowledge/search?q=&project_id=; GET/PATCH /knowledge/preferences; POST /knowledge/vault/validate, /preview-sync, /sync, /disconnect; GET /knowledge/vault/status |
| Project history | GET /history, /history/:project_id; POST /:project_id/extract,/reuse,/restore |
| Agents | GET/POST /agents; GET/PATCH/DELETE /:id; POST /:id/clone,/enable,/disable,/start,/pause,/resume,/stop,/restart,/reassign; GET /:id/runs,/health; GET/POST /agent-adapters; GET/PATCH /agent-adapters/:id; POST /agent-adapters/:id/probe, /enable, /disable |
| Crew (#186, owner session + CSRF for writes) | GET/POST /crew (q, role, engine_kind, enabled, archived); GET/PATCH/DELETE /crew/:id (PATCH needs row_version; reporting cycles → 400 CREW_MANAGER_CYCLE; DELETE refused while others report to the member); POST /crew/:id/enabled, /archived, /duplicate; GET /crew/:id/activity (audit trail); PUT/DELETE /crew/:id/skills/:skill_id (pinned revision, 400 CREW_SKILL_DUPLICATE). Validation: `name` and `responsibilities` required on create (a duplicate inherits them); `role` optional (internal, default `Crew Member`); `brain_mode=integration` requires `brain_integration_id` and `brain_model`; `report_channel_integration_id` (empty = Notification In-app) must be an enabled notification instance with `notify_alerts`, an already saved unavailable one is kept. Readiness (`draft`/`incomplete`/`ready`/`unavailable`/`disabled`) is computed from integration evidence. See CREW section in ARCHITECTURE.md |
| Skills (#184) | GET/POST /skills (search: q, origin, category, enabled); GET/PATCH/DELETE /:id (PATCH Custom only, base_revision required; DELETE Custom/Imported only); POST /:id/enabled,/duplicate; GET /:id/export (ZIP), /:id/files?path=; GET /skills/capabilities; POST /skills/imports/preview; POST /skills/imports/:token/confirm; DELETE /skills/imports/:token. See SKILLS.md |
| Workflows | GET/POST /workflows; GET/PATCH/DELETE /:id; POST /:id/validate,/dry-run,/run,/enable,/disable,/rollback; GET /:id/runs,/versions; POST /runs/:rid/pause,/resume,/cancel,/approve |
| Health | GET /health/agents, /health/providers, /health/incidents; GET public minimal /healthz (no info); /readyz internal |
| Recovery | GET /recovery/incidents, /:id; POST /:id/retry,/resume,/restore-checkpoint,/reassign,/escalate,/resolve |
| Logs | GET /logs, /logs/:id, /logs/export (bounded redacted) |
| Usage | GET /usage/summary,/series,/events,/export; GET/PATCH /usage/budgets/:id |
| Resources | GET /resources/current,/history,/guard; POST /resources/cleanup-plan then owner-confirm |
| Integrations | GET/POST /integrations; GET/PATCH/DELETE /:id; POST /:id/test,/connect,/reconnect,/disable,/rotate-secret; credential input write-only; owner-confirmed `POST /:id/verify-execution`, `/verify-inference`, `/send-test`, `/tools/call` (MCP), `/vault/sync`, `/vault/write`; `GET /:id/vault/notes[?q=]`, `/vault/notes/{note}`; `GET|POST /:id/github/{resource}`. Alerts: `GET /api/v1/alerts`, `POST /api/v1/alerts/read` |
| Notifications | GET /notifications,/unread; POST /:id/read,/unread,/archive,/dismiss; preferences are GET/PUT /settings/notifications |
| Settings | GET/PATCH /settings/appearance; GET/PUT /settings/notifications; GET/PUT /settings/configuration (export/import); GET/POST /settings/backup (configuration only); data backup and restore are the owner CLI, not HTTP; auth change endpoint above |
| Webhook | POST /webhooks/github (raw bounded body HMAC before parse, dedup delivery + repo scope) |
| Operations | GET /operations/:id; POST /operations/:id/cancel only safe cancellable jobs |

Paths with leading /:id in rows are relative to named resource unless explicitly absolute. Final OpenAPI enumerates each literal path with request/response schemas, auth scopes and statuses. No harmful arbitrary git/shell/SQL endpoint.

## Example contract
POST /api/v1/projects/p_123/tasks with Idempotency-Key: task-create-unique
```json
{
  "title":"Add provider health panel",
  "description":"Implement approved requirement",
  "acceptance":[{"id":"A1","text":"Displays measured latency and unavailable state"}],
  "requirement_refs":["REQ-UI-001"],
  "prd_version_id":"pv_17",
  "prototype_version_id":"uv_08",
  "priority":"normal"
}
```
202 returns task {id,lane:"planned",substatus:"provisioning",issue:null,branch:null,revision:1} plus operation id. When verified, task fields issue {number,url}, branch {name,base_sha}, substatus ready. POST dispatch requires approved versions, acceptance, exact branch policy, dependencies, scoped agent, healthy capacity and budget. Event for change includes actual task status. Never accept lane=completed from client. PR approve {head_sha,base_sha,acceptance_evidence_ids}; merge request revalidates and records approval, never blindly mutates. Revision before merge invalidates approval; after merge creates task with parent.

Prototype PATCH draft body {base_revision,commands:[{op:"set_style",node_id:"node_1",device:"desktop",property:"padding",value:"16px"}]} with If-Match; scope nodes + revisions, server sanitizes. AI proposal returns allowed patches with base revision, selected IDs, expiry, before/after; no auto apply. Approval snapshots canonical digest. Export generated from sanitized data only.

## SSE
GET /events?project_id=&topics=, auth + same-origin; content-type text/event-stream, id = persisted sequence, event = topic (task.updated, operation.updated, run.progress, run.state, incident.updated, pr.updated, notification.created, usage.updated, resource.sample, integration.state, auth.revoked), data {v,seq,ts,entity_id,project_id,payload}. Last-Event-ID replay ordered and scoped, dedup client by sequence; retention gap -> resync event then snapshot re-fetch; heartbeat ~15s, reconnect backoff jitter, bounded per-client buffer, close on revocation/overflow, no secrets. Polling fallback with explicit degraded state. Do not stream model raw prompts/tool secrets. Implemented in T20 (#157): `GET /api/v1/events?topics=integration.state` (the only topic served so far) streams integration status changes from the durable `events` table, woken by committed changes (no polling), with `Last-Event-ID` replay and at most 8 subscribers; other topics return 400 until their tasks ship. `POST /api/v1/integrations/{id}/send-test` (`{confirm:true}`) sends one fixed test message for Telegram/Discord/e-mail on a connected instance.

## MCP
Agent-facing interface, not owner UI. Prefer stdio local or private network authenticated transport compliant with pinned MCP spec/SDK verified in spike. Capability registry, tool schemas, scope checks/limit/timeouts and correlation ID for every call; no token passthrough or universal shell. MVP tools:
- project.get/list (allowed projects), prd.get_approved, prototype.get_approved, wiki.search/read, roadmap.list, task.list/get, task.claim, task.report_progress, task.checkpoint, task.request_review, task.request_revision, task.report_failure, artifact.attach (validated references), knowledge.search/propose, skill.get_validated, git.get_context, git.request_pr (task-linked development only), workflow.get_state.
- Tool task transitions via shared services, cannot mark Completed, approve PR, change secrets, provision arbitrary repo or merge to main. Worker tokens scoped to run/task/project and expiration/lease fence; read-only by default. Owner approval tools never exported to agents.
- Tool result {ok,data?,error:{code,message,retryable},correlation_id}. Enforce max return sizes and pagination/context budget; reject unsupported version; test real configured adapter interoperability in T05; require non-Hermes acceptance before release, expose only supported capabilities. Model content and skill files are untrusted, not permission instructions.

## Local-first project, agent and knowledge contracts (1.1)
- POST /projects returns 202 {project_id,operation_id,local_storage_state,scm_state}; local project record committed before remote call; local folder operation reconciles across restarts. GET P returns local_storage_state (preparing/ready/blocked), scm_state (not_configured/pending/connected/degraded/blocked), last_verified_at nullable. Local-ready manual edits allowed regardless of SCM. POST P/retry-provision requires idempotency key + authorized repo scope. No fabricated remote identifiers; task provision pending until actual issue/branch verified. Dispatch blocked 409 SCM_NOT_VERIFIED or LOCAL_STORAGE_NOT_READY.
- GET /agent-adapters lists configured adapters and available supported kinds, not assumed installed. POST accepts kind, transport, bounded config and credential input write-only; probe owner-only and safe, returns actual capability/version/health or safe error. Agent actions require enabled compatible capability; no selected agent → 409 AGENT_NOT_CONFIGURED, incompatible → 422 AGENT_CAPABILITY_MISMATCH, not healthy → 503 AGENT_UNAVAILABLE. AI-assisted operation without verified model/source returns MODEL_NOT_CONFIGURED; manual action remains available. Config change invalidates cached probe; no automatic install/login. GET /healthz and private readiness do not fail because optional adapters absent.
- GET /knowledge/preferences returns {mode:"native"|"native_plus_obsidian",obsidian_opt_in:boolean,access_mode:"read_only"|"read_write"|null,vault_status:"disabled"|"not_configured"|"validating"|"connected"|"degraded"|"invalid",last_validated_at,last_sync_at,safe_error_code,config_revision}. Mode is effective: native_plus_obsidian only with healthy connected binding; native on disabled/unavailable/invalid, while obsidian_opt_in preserves owner intent. First-run default native/false, no vault checks. PATCH accepts explicit owner opt-in and authorized binding ref (server-visible relative path + approved root configured via local admin) with If-Match. POST /knowledge/vault/validate validates scope/existence/read and requested write capability before sync; read-only makes no writes; owner-consented write probe cleans temporary file. Return validation state and safe error codes VAULT_NOT_CONFIGURED/VAULT_NOT_FOUND/VAULT_ACCESS_DENIED/VAULT_WRITE_DENIED/VAULT_OUTSIDE_ROOT/VAULT_UNAVAILABLE. No arbitrary path enumeration or sensitive absolute paths. POST /preview-sync describes bounded changes, conflicts and scope; POST /sync confirms preview/revision and idempotency; reject stale/reconfigured/nonconnected sync, preserve local state. POST /disconnect sets opt-in false, fences sync, preserves local notes and external files. Native note routes always work even when external validation fails. SSE integration/knowledge status changes include freshness, safe error and selected mode; no secrets/path leakage.

## GitHub connection and co-author contract (1.3)
- /integrations GitHub DTO: mode(disconnected/supervised/scoped_token/own_app), verified actor id/login/type, optional App/installation metadata when actually used, selected immutable repo IDs, scoped capability summary, health, expiry/last_verified, policy state. Connect/reconnect owner-only after local project exists; accept authorized refs/write-only protected credential input only; never return raw token/key or accept arbitrary author override. Supervised owner CLI credentials remain outside service. Test/disable/rotate owner-only CSRF-protected. No broker or GitHub OAuth required for Crewbit password login.
- P/repository/connect binds verified repository and actor + current revision; 202 operation. Wrong actor/repo/permission/policy fails safe 403/409/422; retryable dependency unavailable 503; no broader credential fallback. Existing disconnected local drafts remain usable. POST P/repository/attribution/revalidate owner-only bounded verification, never creates commits.
- GET/PATCH P/repository/attribution/preferences returns/updates explicit opt-in boolean and consent revision (If-Match; owner-only PATCH CSRF). Official public manifest display identity ID/email/name/revision and verification state read-only; disabled/identity pending valid, arbitrary email/login input forbidden. No opt-in unless verified official identity. GET P/repository/attribution returns primary/committer/actor/expected and observed coauthors, exact SHA/message verification, reachability, safe refs/timestamps and consent/omission state. GET P/repository/contributors returns observations paginated with explicit pending/unknown; POST P/repository/contributors/observe stores owner observation with evidence (not automatic sidebar claim).
- PR response includes provenance and actual expected/observed trailer + account association; current base/head required for approval/merge gate. Verify raw commit message and linked authors via Commit.authors GraphQL or approved owner evidence; REST author only is insufficient. Explicit opt-out/waiver records reason on verification failure, no forged credit. Agent cannot choose arbitrary author/coauthor or change consent.
- Main release endpoint prepare read-only plan/record external human release only; no automated main write route. GET P/releases/:id/attribution returns mapped original/resulting SHA, default branch/linked authors/reachability and separate display observations. MCP scoped operations may request merge/revision only; cannot obtain credential, change author, co-author policy, rule or main. No issuer/broker API. See GITHUB_ATTRIBUTION.md.

## Implemented T07 document endpoints

Authenticated project-scoped endpoints are available under
`/api/v1/projects/{project_id}`:

- `GET /prd`, `GET|POST /prd/versions`, `POST /prd/approve`, `POST /prd/revise`, `POST /prd/convert`
- `GET|POST /wiki`, `GET /wiki/search`, `GET|POST /wiki/{note_id}/versions`

Mutations require the owner session and in-memory CSRF token. PRD versions are
immutable and approval is bound to the exact current version. Wiki Markdown is
stored natively and FTS search remains available without optional integrations.

## Roadmap & Kanban (T08)

Authenticated owner routes are project-scoped and require the existing CSRF header for mutations:

- `GET/POST /api/v1/projects/{project_id}/roadmap/milestones`
- `GET/POST /api/v1/projects/{project_id}/tasks` (optional `lane` filter)
- `GET /api/v1/projects/{project_id}/tasks/{task_id}/history` lists task revisions and recorded PR heads, newest first. Local edits record an applied revision in the same transaction. PR state alone is not proof of checks.
- Task creation accepts optional `dependencies` (up to 256 same-project task IDs); task and edges commit atomically.
- `PUT /api/v1/projects/{project_id}/tasks/{task_id}` replaces local unlinked planned/backlog draft fields using `row_version`; conflict on stale or ineligible draft. Dependencies are preserved.
- `GET/POST /api/v1/projects/{project_id}/tasks/{task_id}/dependencies`

Dependency insertion rejects self-edges and transitive cycles. Provisioning retries use the durable `provision_operations.operation_key` ledger so an issue/branch retry is idempotent.

## GitHub Development Workflow (T09)

SCM routes are owner-authenticated and mutation routes require CSRF. Connection is metadata-only until the provider actor, repository, default branch (`main`), and protected `development` policy are verified:

- `GET /api/v1/projects/{project_id}/scm`
- `POST /api/v1/projects/{project_id}/scm/connect`
- `GET/PATCH /api/v1/projects/{project_id}/scm/attribution`
- `POST /api/v1/projects/{project_id}/scm/pull-requests`

PR requests reject non-`development` bases and non-`issue/<number>-...` branches. Attribution remains explicit opt-in and identity-pending by default; no credentials or remote merge is performed by these routes.

## Prototype Editor Foundation (T10)

Authenticated project-scoped prototype routes:

- `GET/POST /api/v1/projects/{project_id}/prototypes`
- `GET/PATCH /api/v1/projects/{project_id}/prototypes/{page_id}/draft` (PATCH requires `base_revision`)
- `GET/POST /api/v1/projects/{project_id}/prototypes/{page_id}/versions` (POST requires `base_revision`; returns the same immutable snapshot for retries against that revision)
- `GET /api/v1/projects/{project_id}/prototypes/{page_id}/export`

Draft trees are JSON-only, reject scripts, event-handler attributes, and `javascript:` URLs, and use optimistic revision checks. Export returns sanitized canonical data only.

Property/code synchronization uses a typed allowlist for style declarations, deterministic CSS serialization, device overrides, and optimistic `base_revision` PATCH updates. Invalid declarations are dropped before export; revision conflicts are surfaced to the caller and never overwritten automatically.

T13 reuses immutable prototype version snapshots for comparison/restore. Component instances carry scoped overrides and can be detached without mutating their master; asset validation accepts only bounded image/font MIME types and rejects traversal names.

T14 edit proposals are explicit pending records scoped to node IDs and a base revision. Apply rejects stale revisions or scope mismatches; discard is non-mutating, and comments remain attached to the proposal.

T15 native knowledge remains canonical and versioned locally. Template instances are cloned before use; note saves use expected-version checks, history restores create new versions, and optional external sync reports disabled/native-only/ready/conflict without probing an unapproved vault.

T16 agent/skill management remains capability-gated: adapter discovery is read-only, unavailable runtimes cannot execute skills, and assignment rejects capability mismatches. Manual mode remains valid with zero configured adapters.

T17 workflows use validated DAG versions, side-effect-free dry runs, explicit approval before execution, rollback as a run-state transition, and deterministic workflow/event idempotency keys.

T19 logs are append-only with secret redaction and level filtering; usage metrics aggregate tokens, duration, and cost deterministically.

### PRD schema versions

Read `schema_version` on each snapshot. Version 1 is historical and read-only in the editor. New writes use schema 2: overview, requirements, core_features, user_flow, architecture, database_schema, tech_stack, acceptance_criteria, security_requirements, performance_budget, testing_strategy. Missing draft sections become empty strings. Approval requires all eleven nonblank, exact current version ID and a new owner action. Send `base_version_id` when updating a draft. Stale versions conflict.

Only an authenticated CSRF-protected `POST /api/v1/projects/{project_id}/prd/convert` with `{"base_version_id":"<current legacy id>","confirmed":true}` converts a legacy head. Maps problem → overview, requirements → requirements, flows → user_flow, security → security_requirements. Other fields remain verbatim in `preserved` and follow subsequent drafts. No ordinal mapping. Returns 201 with an unapproved draft and `legacy_id`. A repeat against the stale head conflicts; no second conversion. Old approvals are never transferred.

### Roadmap revisions

GET /api/v1/projects/{project_id}/roadmap returns current phases, latest
approved PRD ID, newest-first publications, draft flag and opaque token.
PATCH the same resource with that token and action edit (phase, empty id for
creation, tasks replaces the milestone assignment set), move (id and up),
or publish (snapshot the reviewed plan). Requires owner, CSRF and an approved
PRD. A stale plan or changed approval returns conflict. Dates are both blank
or ordered ISO dates in 2020–2045. Predecessors must be in-project and acyclic.
Owner labels do not dispatch work. Assignment updates are immediate; lane
membership is not verified progress.

Prototype writes accept a page tree with type page and up to 256 children
(262144 bytes serialized). Unique ASCII IDs, heading/text/button layers,
plain text only (8192 bytes per layer, no angle brackets). Legacy ID-only
nodes are retained for storage compatibility. Unsupported stored trees
remain readable via JSON export; they are not rendered. A revision snapshot
is not approval. Restore writes a new draft using the current base revision.

### Wiki revision concurrency

Owner-authenticated Wiki creation writes the note and initial version atomically.
POST a new version with If-Match containing the quoted current version ID.
A mismatch returns 409 without appending a version. The header remains optional
for older clients. Search returns project-scoped note_id, version_no and title.
A search result may identify a historical version; editing requires the latest
version in the UI. Manual notes do not imply repository verification.

### Local SCM request history

Owner-authenticated GET /api/v1/projects/{project_id}/scm/pull-requests
returns at most 100 local records ordered by created_at and id descending.
POST rejects duplicate (project, issue, head) and unavailable or out-of-project
task references with 409. A 202 records local intent only. Neither this record
nor a client-provided policy flag proves GitHub access, protection, or CI.

### Delivery history

Owner-only GET P/ci/runs and GET P/releases return up to 100 cached
observations (observed_at in Unix milliseconds, newest first). The connection
ID, revision and repository ID must all match the selected project. Empty
means no matching observations, not a successful sync. There is no browser
ingestion endpoint, retry, approval or publication capability in this slice.

### Native library

Owner-only /api/v1/knowledge routes use optional project_id; omission means
global only. GET /notes and /search?q= return up to 200 newest summaries;
search matches a literal FTS phrase in the current revision only. POST /notes
takes title and markdown. GET /notes/{note_id}/versions returns newest first.
PATCH /notes/{note_id}/draft takes base_version_id and markdown; POST
/notes/{note_id}/restore takes base_version_id and version_id from that note.
Mutations require CSRF, append atomically (201), and reject stale bases (409).
Library rows have scope library and are excluded from Wiki reads and writes.

### Native global template drafts and project history
Owner-only GET /api/v1/templates lists the newest 200 global drafts; POST accepts
title, category (architecture/database/ci/code/security) and inert Markdown up
to 30000 bytes. PATCH /templates/{id} appends title and markdown as an immutable
revision. POST /templates/{id}/pin changes pinned only. Both require row_version
(409 if stale); all writes require CSRF. GET /templates/{id}/versions returns
the latest 50 snapshots. GET /api/v1/history lists up to 200 archived projects
or nonempty projects with all tasks done and completed, with live local counts
including connection-fenced release observations. Counts are not archive snapshots.

### Automation authoring slice
Owner-only GET/POST /api/v1/{agents,workflows}, PATCH /:id and GET
/:id/versions operate on local inert drafts only (200 latest summaries,
50 latest revisions per draft). Writes require CSRF. Supply name (1–100
characters), category and content (up to 30000 bytes); PATCH also requires
row_version, with stale or wrong-kind writes rejected as 409. Agents use
custom instructions and manual workflows a linear
outline of 1–32 nonempty lines of up to 200 characters. These records are
not runtime identities, validated skills, executable DAGs or authorizations.

### Skill Registry (#184)
Owner-only, CSRF on writes. `skills` replaces the earlier inert skill drafts (those are migrated once as Custom skills). Errors use the shared problem format with stable field codes, e.g. `SKILL_NAME_TAKEN`, `SKILL_NAME_RESERVED`, `SKILL_PROTECTED` (Built-in removal), `SKILL_READ_ONLY` (editing Built-in/Imported), `SKILL_REVISION_CONFLICT`, `UNSAFE_PATH`, `UNSAFE_ENTRY`, `FRONTMATTER_*`, `PATH_NOT_ALLOWED`, `SOURCE_*`, and the outbound codes (`ENDPOINT_BLOCKED`, `REDIRECT_NOT_FOLLOWED`, ...). Import is two-step: `imports/preview` fetches and validates (nothing is stored except a 15-minute in-memory review token, max 8), `imports/:token/confirm` installs exactly the reviewed content. `GET /skills` returns metadata only; content is read per skill or per file.

### Local monitoring
Owner-only GET /api/v1/recovery/incidents returns at most 200 current job
signals, newest update first. Failed and paused jobs retain their status;
running jobs with lease_expires_at <= server time are labelled lease_expired.
This is a read-only projection, not incident history or a heartbeat diagnosis.
Only job ID, status, attempt counts, update and lease timestamps are returned.
Agent Health reads configured adapters from GET /api/v1/agent-adapters.

### Project token charges

Owner session required. Under /api/v1/projects/{project_id}/usage:

- POST /events requires CSRF and one confirmed, final billing record. Send
  confirmed=true, provider (lowercase), request_id (provider-unique), model,
  occurred_at (Unix ms), input_tokens and output_tokens (inclusive counts),
  cost_micros (integer millionths of currency), currency (three uppercase
  letters), and optionally a job_id already bound to this project. A historical
  receipt without a job contributes to the project only. Send both money fields
  null for unavailable pricing; explicit zero means a reported free request.
  Do not submit provisional values: records are immutable. Exact replay returns
  204, new import 201, conflicting provider/request_id 409. The server labels
  imports owner_import; they are not independently verified provider data.
- GET /summary returns lifetime totals grouped by currency and pricing_source.
  consumed_units is the sum of cost_micros in that group. Monetary and token
  totals are decimal integer strings. Empty results mean no records. Do not
  add currencies together or interpret missing reports as free usage.
- GET /usage/crew lists the Crew Members (id, name at their latest execution,
  at most 200) with executions in the project. GET /summary?crew=<id> counts
  only usage of that Member's executions. Imported receipts not bound to a Crew
  execution appear only in the unfiltered totals.

### Local telemetry

Owner session required. GET /api/v1/projects/{project_id}/logs returns the
latest 200 scoped job changes in descending sequence order. Only sequence
(decimal string), job ID, stored status, attempts, job update time (Unix
ms) and, for Crew executions, crew_id and crew_name (null otherwise) are
projected. ?crew=<id> returns the latest 200 changes of that Crew Member.
The browser filters and exports this window only.
GET /api/v1/resources/current reports global stored queued/running/paused
counts, sample time (Unix ms), and logical SQLite bytes including free pages,
excluding WAL. Running includes expired leases. Neither endpoint probes hosts.
`engines` lists each running Crew execution with its Engine's process count,
resident memory and CPU (null when the host cannot report them); it is the
only host reading, taken when asked and only while something runs.

### Workspace inbox and appearance
Owner-only GET /api/v1/notifications returns the most recent 200 paused or
failed project transitions, including archived items. Counts and filters
apply to this window. PATCH with sequence (decimal string) and action
(read, unread, archive or restore) sets one flag idempotently, preserving
the other. This does not change the job or deliver an external message.

GET /api/v1/settings/appearance returns null until saved. PATCH accepts
theme (light/dark), locale (en/id), and the last revision (zero for first
save). Conflicting writes return 409. Both PATCH routes require CSRF.

- Crew Engine/Brain/Model (#186): `GET /api/v1/crew/compatibility` returns the registry verdict for each enabled Engine × Brain instance pair. Crew writes take `brain_integration_id` + `brain_model` (the old `brain_mode` is gone and rejected as an unknown field) and `fallback_enabled`, `fallback_brain_integration_id`, `fallback_model`. New codes: CREW_ENGINE_UNAVAILABLE, CREW_BRAIN_UNAVAILABLE, CREW_ENGINE_BRAIN_INCOMPATIBLE, CREW_FALLBACK_BRAIN_REQUIRED, CREW_FALLBACK_MODEL_REQUIRED, CREW_FALLBACK_NEEDS_PRIMARY, CREW_FALLBACK_IDENTICAL. PATCH now rejects unknown fields. `GET /integrations/:id/models` also lists the configured model.

- Crew `avatar` is read-only and derived from `name` (first two characters, trimmed, upper-cased); it is no longer accepted as input.

- Crew executions (#186): `POST /api/v1/crew/{id}/executions` (`project_id`, `task`, optional `task_ref`, `max_duration_s`, `max_requests`, `max_tokens`, `max_fallbacks`; owner session + CSRF; `Idempotency-Key` honoured) returns 202 with the execution or a refusal code (`CREW_NOT_CONFIGURED`, `CREW_DISABLED`, `CREW_ENGINE_UNAVAILABLE`, `ENGINE_CANNOT_ENFORCE_BRAIN`, `ENGINE_RUNNER_UNAVAILABLE`, `CREW_ENGINE_BRAIN_INCOMPATIBLE`, `CREW_BRAIN_UNAVAILABLE`, `CREW_MODEL_UNKNOWN`, `CREW_FALLBACK_INVALID`, `CREW_BUSY`, `EXECUTION_LIMIT`, `LIMIT_INVALID`, `TASK_INVALID`, `PROJECT_NOT_FOUND`). `GET /api/v1/crew-executions`, `/{id}`, `/{id}/events`, `POST /{id}/cancel`. The loopback-only Brain Gateway (`/gateway/v1/chat/completions`, `/gateway/v1/responses`, `/gateway/v1/messages`; streaming pass-through) is for Engine runners, authenticated by the execution token, never by the owner session.

- Crew autonomy (#186 slice 3): owner-only (session + CSRF) `GET/PUT /api/v1/crew-policy` (`expected_version` optimistic, unknown fields rejected; default autonomy off) and `GET/PUT /api/v1/crew/{id}/grants` (`recruit`, `knowledge_write`, `skill_write`, `report`; default all false). `POST /gateway/v1/mcp` is a loopback-only MCP (streamable-HTTP JSON-RPC) endpoint for running Engines, authenticated by the execution token only (never the owner session); tools: `crewbit_crew_search/inspect`, `crewbit_recruitment_propose/status` (proposals only; the legacy direct `crewbit_crew_recruit` was removed in #216), `crewbit_skill_search/inspect/create/update`, `crewbit_knowledge_search/read/create/import/update`, `crewbit_report_redundant_knowledge/skills`, `crewbit_report_submit`. Refusals: `AUTONOMY_DISABLED`/`NOT_GRANTED`, `OPERATION_STATE_AMBIGUOUS`, `EXTERNAL_WRITE_NOT_SUPPORTED`, limit/duplicate/scope codes. No endpoint or tool lets a token delete anything. Recruitment approval (#216): owner-only `GET /api/v1/crew-recruitment` (status/crew_id/task_id/limit/before; keyset), `GET|PATCH /api/v1/crew-recruitment/{id}`, `GET …/{id}/history`, `POST …/{id}/approve` (`expected_revision`, `confirm:true`), `POST …/{id}/reject`, `POST …/{id}/cancel` (the detail and approve responses carry `request.configuration`, the owner configuration contract in ARCHITECTURE.md; unknown `config` fields such as schedule or budgets are refused); 409 on stale revision or a stable refusal code (e.g. `ENGINE_REQUIRED`, `CREW_LIMIT_REACHED`, `RECRUITMENT_POLICY_REVOKED`).

- Crew executions list (#186 slice 4): `GET /api/v1/crew-executions` also accepts `project_id`, `state`, `engine_kind`, `offset` (0–100000) and `limit` (1–200, newest first). Lifecycle notifications (in-app) are raised on start and on completed/failed/cancelled/interrupted.

- Notification records (#203): `GET /api/v1/alerts` accepts `unread=true`, `read=true` (only read records), `offset` (0–10000) and `limit` (1–100), newest first, and returns `unread` (the true backend count). `POST /api/v1/alerts/read` (`ids` or `all`; owner session + CSRF) marks records read without deleting them. A session restored after a page reload is read-only until the owner signs in again, so the modal asks for that instead of failing silently.

- Crew working schedule (#207 Slice 1, owner session; writes need CSRF): `GET /api/v1/crew-schedule` (`q`, `mode`, `state` = `on_duty|off_duty|paused|disabled|not_scheduled`, `offset`, `limit` 1–100) returns `{overview, items, total, observed_at, heartbeat_presets, heartbeat_default_s}`; `GET /api/v1/crew-schedule/{id}` adds the owner's bounded schedule history (`offset`, `limit` ≤ 100). `PUT /api/v1/crew-schedule/{id}` saves `{mode, enabled?, time_zone?, all_day?, days?: ["mon".."sun"], start?: "HH:MM", end?: "HH:MM", heartbeat?: {enabled, interval_s?}, row_version, confirm_autonomous?}`; omitted fields keep the stored value (Manual default for a never-configured member); `row_version: 0` creates; unknown fields (Engine, Brain, Model, grants, limits) are refused (400/422); entering Autonomous needs `confirm_autonomous: true`. `POST …/{id}/pause` and `…/resume` take `{row_version}` and apply only to Scheduled or Autonomous members. Stable codes: `SCHEDULE_TIMEZONE_INVALID`, `SCHEDULE_DAYS_EMPTY`, `SCHEDULE_DAYS_INVALID`, `SCHEDULE_TIME_INVALID`, `SCHEDULE_WINDOW_EMPTY`, `SCHEDULE_HEARTBEAT_INVALID`, `SCHEDULE_MODE_INVALID`, `AUTONOMOUS_CONFIRMATION_REQUIRED` (400), `SCHEDULE_STALE` (409), `SCHEDULE_NOT_AUTOMATIC` (400). Every item carries `dispatch: {active: false, reason: "SCHEDULER_NOT_AVAILABLE"}`: nothing is dispatched in Slice 1. `GET /api/v1/crew-health` items gain `scheduling` and accept `scheduling=<state>`.
- Scheduler (#207 Slice 2, owner session; writes need CSRF; none of these is reachable with an execution token): `GET /api/v1/crew-scheduler` → `{dispatch:{active,reason,global_paused,global_paused_at}, automatic_crew, authorized_crew, open_dispatches, automatic_concurrency_limit}`; `POST /api/v1/crew-scheduler/pause|resume` (global, idempotent, `{dispatch, changed}`); `GET|PUT /api/v1/crew-scheduler/policy/{crew}` (PUT body `{authorized, projects[], priorities[], allow_unassigned, allow_events, per_execution:{max_duration_s,max_requests,max_tokens,max_fallbacks}, per_period:{executions,requests,tokens,fallbacks}, row_version}`, `deny_unknown_fields`, `0` creates; stable codes `POLICY_PROJECTS_INVALID`, `POLICY_PROJECT_UNKNOWN`, `POLICY_PRIORITIES_INVALID`, `POLICY_LIMIT_INVALID`, `POLICY_PERIOD_TOO_SMALL`, `VERSION_CONFLICT`; GET also returns defaults, the current period and its usage); `POST /api/v1/crew-scheduler/policy/{crew}/revoke` (stops dispatch, cancels automatic executions); `GET /api/v1/crew-scheduler/heartbeat/{crew}?before&limit` (state plus keyset-paged evaluations); `GET /api/v1/crew-scheduler/tasks?crew_id` (assigned and assignable); `PUT /api/v1/crew-scheduler/tasks/{id}/assignee {crew_id, ready?, row_version}`. `GET /api/v1/crew-schedule*` items now carry `authorization` and a per-member `dispatch {active, reason, global_paused}` (reasons listed in ARCHITECTURE.md) and real Heartbeat facts (`last_at`, `next_at`, `last_outcome`, `last_signal`, `evaluations`, `consecutive_failures`, `backoff_until`, `blocked_code`, `last_execution_id`).
- Crew Health & Recovery (#205, owner session; writes need CSRF): `GET /api/v1/crew-health` (`q`, `config`, `availability`, `activity`, `attention`, `days` 1–365, `offset`, `limit` 1–100) returns `{overview, items, total, period_days, observed_at}`; `GET /api/v1/crew-health/{id}` adds skills, authorized tools, grants, runner capability and recent incidents. `GET /api/v1/crew-recovery/incidents` (`q`, `crew_id`, `project_id`, `category`, `eligibility`, `review` = `unacknowledged|acknowledged|resolved|unresolved`, `range` = `24h|7d|30d`, `offset`, `limit` 1–100; scans the newest 1000, `truncated` says so) and `/{id}`; `POST …/{id}/acknowledge`, `…/resolve` (`reason` ≤ 500), `…/retry` (`task`, `confirm_cost: true`, optional limits; 202 with the new `CrewExecution`, `retry_of` set; refusals are 400/409 with stable codes `COST_CONFIRMATION_REQUIRED`, `RETRY_NOT_RECOVERABLE`, `RETRY_SIDE_EFFECTS`, `SAFE_CONTINUATION_UNAVAILABLE`, `INCIDENT_RESOLVED`, `ACKNOWLEDGEMENT_REQUIRED`, `NEW_LIMITS_REQUIRED`, `RETRY_EXISTS`, `RETRY_LIMIT`, `RETRY_NOT_ELIGIBLE` or any ordinary start refusal), `…/resume` (always 409 `RESUME_UNSUPPORTED`). `GET /api/v1/recovery/incidents` is the unchanged generic job-signal list.

- Task continuity (#207 Slice 3b; owner session; writes need CSRF; unreachable with an execution token; bodies use `deny_unknown_fields`): `GET /api/v1/crew-scheduler/tasks/{id}/progress` → `{progress:{task_id, revision, checkpoint_revision, continuation, end_reason, steps[{id,title,kind,state,evidence[]}], counts, percent|null, current_step, last_completed_step, next_action, blockers[], decisions[], artifacts[{path,digest,state}], repo, executions[], native_engine_checkpoint:false}, evidence}`; `GET …/progress/revisions?before&limit` (immutable, newest first); `GET …/progress/checkpoint`; `GET …/continuation` (`manual` and `automatic` eligibility with stable codes `TASK_NOT_ASSIGNED`, `TASK_CLAIMED`, `TASK_BLOCKED`, `RECOVERY_REQUIRED`, `SIDE_EFFECTS_UNRESOLVED`, `OWNER_REVIEW_REQUIRED`, `AWAITING_VERIFICATION`, `CONTINUATION_LIMIT`, `TASK_COMPLETE`); `POST …/progress/verify {step_ids[], expected_revision}`; `POST …/progress/review {continuation:"continuable"|"blocked", expected_revision, accept_repository?}`; `POST …/continue {crew_id, expected_revision, acknowledge_side_effects?, max_duration_s?, max_requests?, max_tokens?}` → `202 {execution_id, revision}` (refusals are 409 with a stable code such as `TASK_PROGRESS_STALE`, `CREW_NOT_ASSIGNED`, `ARTIFACT_MISSING`, `ARTIFACT_MODIFIED`, `REPO_BRANCH_CHANGED`, `REPO_CHANGED`). Execution-bound tools: `crewbit_task_progress_read`, `crewbit_task_progress_report`, `crewbit_task_request_completion` (visible only for an execution that has a Task).

- Task budget (#207 Slice 3b corrective; owner session): `GET /api/v1/crew-scheduler/tasks/{id}/budget` → `{budget:{limits:{executions,requests,tokens,duration_s,fallbacks}, explicit, row_version, set_by, updated_at, default_rule}, usage:{charged:{...}, unmeasured_executions, in_flight, measured_input_tokens, measured_output_tokens}, next_execution_would_exceed: null|"TASK_BUDGET_EXECUTIONS|REQUESTS|TOKENS|DURATION|FALLBACKS", cost:{tracked:false, reason}, unknown_usage_rule}`; `PUT` the same path with `{max_executions, max_requests, max_tokens, max_duration_s, max_fallbacks, row_version}` (`deny_unknown_fields`; `0` creates; `400 TASK_BUDGET_INVALID`, `409 VERSION_CONFLICT`). Continue Task and automatic dispatch refuse with `TASK_BUDGET_*` once a limit would be exceeded. Working-tree refusal codes on Continue Task/Heartbeat: `REPO_CONFLICTS`, `REPO_IDENTITY_CHANGED`, `REPO_DETACHED_HEAD`, `REPO_BRANCH_CHANGED`, `REPO_CHANGED`, `WORKTREE_CHANGED`, `WORKTREE_MISSING`, `WORKTREE_UNVERIFIABLE`.

- Task continuity UI support (#207 Slice 3c; owner session): `GET /api/v1/crew-scheduler/tasks/{id}/progress` is now **read-only for a Task with no progress row** — it returns `{progress: null, evidence: null}` (404 for an unknown Task) and creates nothing; an existing row is still brought in line with the Task's current requirements. `GET …/progress/revisions/{revision}` → `{revision:{revision, boundary, actor, execution_id, at, snapshot, native_engine_checkpoint:false}}` (404 unknown); `GET …/progress/revisions?execution_id=` narrows the immutable history to one Execution. `GET /api/v1/crew-scheduler/tasks[?crew_id]` — `assigned` now also carries `continuation`, `end_reason` and `claimed`, and without `crew_id` returns the bounded (≤200) unfinished assigned work of every Crew Member in one query. `GET /api/v1/crew-health` items gain `work:{unfinished, needs_owner, blocked, review_required, recovery_required, awaiting_verification, budget_exhausted, repository_changed, evidence_changed}` (counts; never affects `attention`). Opening a Task never creates a progress row; owner mutations on a Task with no row use `expected_revision: 1` (the row is created at revision 1 by the mutation itself).

## Crew reports (#216, Slice C)

Owner session required; the two writes also require CSRF.

- `GET /api/v1/crew-reports`: filters `author`, `recipient` (`owner` or Crew id), `project_id`, `task_id`, `execution_id`, `type`, `escalated`; keyset `before`, `limit` 1–100.
- `GET /api/v1/crew-reports/consolidated`: `manager` (omit for the executive view), `project_id`, `days` 1–90.
- `GET /api/v1/crew-reports/{id}`: report, evidence and delivery states.
- `POST /api/v1/crew-reports/{id}/acknowledge`: marks it seen; approves nothing.
- `GET|PUT /api/v1/crew/{id}/report-policy`: delivery switches and `manager_unavailable` (`hold`|`owner`), optimistic `row_version`. Switches never disable approval requests or safety escalations.

No endpoint creates, edits or deletes a report. Engine tool `crewbit_report_submit` accepts `report_type` `progress`|`blocker` plus title, severity and summary; identity, Project, Task and recipient come from the execution, and unknown fields are refused (`REPORT_FIELD_NOT_ALLOWED`). Schemas: `contracts/openapi.json`.

### Project Discovery (#226, Slice B)
Owner session on every route, CSRF on every change. Base `/api/v1/discovery`; shapes in `contracts/openapi.json`.

| Route | Purpose |
|---|---|
| `GET /crew` | All configured Crew Members with avatar, description, Engine/Brain/Model readiness, eligibility, reason code, busy flag and relevant assigned Skills |
| `GET, POST /sessions` | list drafts; create (starts nothing) |
| `GET, PATCH, DELETE /sessions/{id}` | state and budget; edit or mark ready; delete content |
| `PUT /sessions/{id}/budget` | cumulative turns, requests, tokens |
| `GET, POST /sessions/{id}/messages` | paged history; send (`client_id` de-duplicates, `conversation_revision` must match) |
| `POST /sessions/{id}/cancel` | cancel the active turn |
| `POST /sessions/{id}/turns/{turn}/retry` | answer an unanswered latest message again (at most 3) |
| `GET /sessions/{id}/turns/{turn}/events` | turn audit trail |
| `GET, PUT /sessions/{id}/brief` | current brief and proposal; owner save (`expected_revision`) |
| `GET /sessions/{id}/brief/revisions` | history |
| `POST /sessions/{id}/brief/accept`, `/reject` | apply named sections (`overwrite_owner_edits` to replace owner-written ones) or discard |

A refusal carries its stable code in `field_errors[0].code` (for example `ENGINE_PLANNING_BOUNDARY_UNVERIFIED`, `CREW_BUSY`, `DISCOVERY_BUDGET_EXHAUSTED`, `OWNER_EDIT_CONFLICT`).

### Crew-assisted Project provisioning (#226, Slice C)
Owner session on every route, CSRF on every change. Shapes in `contracts/openapi.json`. No route contacts an Engine, Brain or model.

| Route | Purpose |
|---|---|
| `POST /api/v1/discovery/sessions/{id}/provisioning/preview` | compute what would be written from the persisted draft and the given configuration; returns `plan_digest`; writes nothing |
| `POST /api/v1/discovery/sessions/{id}/provisioning` | create the Project, its PRD and the link (`config`, `plan_digest`, `confirm`; `authorize_external` for a new repository). `201` on creation, `200` when the same digest is repeated |
| `GET /api/v1/discovery/sessions/{id}/provisioning` | stored outcome and status |
| `POST /api/v1/discovery/sessions/{id}/provisioning/repository` | `step` = `run`, `reconcile`, `adopt` (with `full_name`) or `skip`; needs `confirm` |
| `GET /api/v1/projects/{project_id}/provisioning` | provenance for a Project created from discovery, or `null` |

Confirmation binds to the digest of the session, brief revision, configuration, repository plan, Crew Member, Skills, starting point and resulting PRD sections. Any change yields `REVIEW_STALE` or `BRIEF_REVISION_CONFLICT`. A draft creates at most one Project (`ALREADY_PROVISIONED`), and afterwards refuses changes with `SESSION_PROVISIONED`. Other codes include `SLUG_TAKEN`, `TURN_ACTIVE`, `EXTERNAL_AUTHORIZATION_REQUIRED`, `REPOSITORY_INTEGRATION_UNAVAILABLE` and `SKILL_NOT_ASSIGNED`.
Status is derived from stored state: `completed`, `repository_pending`, `configuring_repository`, `failed`, `interrupted`, `owner_review_required`.

## Notification preferences, configuration and backup (#23)
`GET /api/v1/settings/notifications` returns `{preferences, revision, held}`; `PUT` takes `{preferences, revision}` (400 invalid, 409 stale). Preferences: `frequency` instant|hourly|daily (daily leaves at 08:00), `severity` all|urgent, quiet hours in an IANA time zone, and `muted` (category → channel kinds). They apply only to external channels and only narrow what a channel already allows; the in-app record is always kept; `error` alerts ignore quiet hours, digests and the severity filter, but not an explicit mute. Held messages are stored (newest 500) and sent as one digest per channel; new preferences re-judge them.

`GET /api/v1/settings/configuration` returns a `crewbit.configuration` document (version 1) with `appearance` (when saved) and `notifications`. `PUT` applies the whole document or nothing; unknown fields are rejected, so it cannot carry credentials, integrations, vault paths or autonomy policy. `GET|POST /api/v1/settings/backup` reads or stores one such document on the server, with the database size. Restoring it is a `PUT` of the stored document after confirmation.
