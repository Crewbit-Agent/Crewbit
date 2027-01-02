# Crewbit — Database & Persistence Specification
Logical schema v1.3; implement additive SQLx migrations and relational constraints with tests. No production data included.

## Conventions
SQLite local disk, WAL, foreign_keys=ON each connection, busy_timeout e.g. 5000ms, pool default 4, short writer transactions, monotonic migrations, backup before destructive changes. UTC timestamps integer milliseconds, UUIDv7/ULID opaque TEXT IDs, SHA-256 canonical content hashes, bool integer CHECK 0/1, status CHECK enum strings, JSON for bounded structured payload only with json_valid and schema version checked by services. Money integer microunits + ISO currency, unknown NULL, token counts nonnegative int64. No floating currency. All mutable entities carry created_at, updated_at, row_version (CAS). Every project-scoped reference validates project ownership using composite unique/project foreign keys or equivalent transaction checks; foreign key ON DELETE RESTRICT for history, CASCADE only disposable join rows. Archive rather than hard-delete records referenced by history. All list queries paginated indexed by updated_at/id or specific sort.

## Entity catalog
Notation PK=id unless stated; FK references indicated; UQ unique; columns listed are minimum. Separate immutable snapshot payload from mutable draft. Add lifecycle timestamps, audit actor and row_version as appropriate.

| Table | Minimum columns / constraints |
|---|---|
| owner_auth | singleton id=1, password_phc, initialized_at, auth_epoch, last_changed; no bootstrap plaintext |
| sessions | token_hash PK, owner_id, auth_epoch, csrf_hash, issued_at, last_seen_at, expires_at, revoked_at; expiry index |
| login_limits | bucket_hash PK, failure_count, reset_at, blocked_until; TTL |
| service_identities | id, name, token_hash UQ, capability_scope_json, expires_at, revoked_at; project/agent bound |
| settings | key PK, json_value, revision; secret values reference secret_refs only |
| secret_refs | id, kind, ciphertext, nonce, key_version, last_rotated_at; key external |
| integrations | id, kind, config_json(nonsecret), secret_ref FK nullable, enabled, config_revision, last_probe/error_code/status, capabilities_json |
| projects | id, slug UQ, name, description, status, output_locale, template_origin, archived_at, local_storage_state CHECK preparing/ready/blocked, storage_relpath UQ, scm_state CHECK not_configured/pending/connected/degraded/blocked, scm_last_verified_at nullable |
| repositories | id, project_id UQ, integration_id, github_repo_id UQ, owner,name, visibility, release_branch, integration_branch CHECK='development', confirmed_base_sha, protection_state, last_sync, github_connection_id FK nullable, observed_default_branch, policy_revision |
| provision_steps | id, project_id, kind(local_storage/repo/branch/issue etc.), operation_key UQ, state, external_id, attempt_count, next_attempt_at, last_error |
| documents | id, project_id, kind(prd/wiki), title, current_draft_id, approved_version_id; UQ(project_id,kind,title) as applicable |
| document_drafts | id, document_id, base_version_id nullable, content_json (sections with stable requirement IDs), row_version |
| document_versions | id, document_id, version_no, canonical_content_json, digest, parent_id, approved_by, approved_at; UQ(document_id,version_no); immutable |
| roadmaps | id, project_id, revision, state, published_at |
| milestones | id, roadmap_id, title, description, due_at, ordering |
| milestone_tasks | milestone_id, task_id, PK pair |
| milestone_dependencies | milestone_id, depends_on_id, PK pair, CHECK distinct; DAG validated transactionally |
| prototypes | id, project_id, name, current_draft_id, approved_version_id |
| prototype_drafts | id, prototype_id, base_version_id, draft_json(schema_version/pages/canonical tree/component/asset refs/token/CSS), revision, saved_at |
| prototype_versions | id, prototype_id, version_no, snapshot_json, digest, approved_by, approved_at, parent_version_id; immutable; UQ(prototype_id,version_no) |
| blobs | digest PK, storage_relpath UQ, MIME, byte_size, created_at, quarantined_at |
| prototype_assets | id, prototype_id, digest FK blobs, name, metadata_json |
| prototype_comments | id, prototype_id, page_id, node_id nullable, draft_revision or version_id, device, x,y normalized, category, body, acceptance, state, task_id nullable; attachment via comment_assets |
| comment_assets | comment_id, blob_digest, PK pair |
| tasks | id, project_id, title, description, acceptance_json, requirement_refs_json, pinned_prd_version_id, pinned_prototype_version_id, lane, substatus, priority, assigned_agent_id, revision, parent_task_id nullable, completion_sha, completed_at |
| task_dependencies | task_id, depends_on_id, PK pair; same project, DAG |
| task_revisions | id, task_id, source_comment_id, reason, acceptance_json, requested_by, head_sha_before, state |
| scm_issues | id, repo_id, github_issue_id, number, task_id UQ, state, url, last_sync; UQ(repo_id,number) |
| scm_branches | id, repo_id, task_id UQ, branch_name, base_sha, head_sha, worktree_relpath, state; UQ(repo_id,branch_name); CHECK name issue/... (service stricter) |
| scm_prs | id, repo_id, task_id UQ, github_pr_id, number, base_branch CHECK='development', head_branch_id, head_sha, base_sha, state, merged_sha, merged_at; UQ(repo_id,number) |
| ci_checks | id, pr_id, provider_run_id, name, head_sha, conclusion nullable, evidence_ref, completed_at; UQ(pr_id,provider_run_id,name,head_sha) |
| approvals | id, target_type, target_id, version_digest/head_sha, base_sha nullable, actor_id, state, approved_at, revoked_at; append-only approval/revocation history |
| releases | id, repo_id, tag, development_sha, release_sha nullable, state, notes, approval_id, external_release_id; UQ(repo_id,tag) |
| template_items | id, scope_project_id nullable, category, title, tags_json, status, pinned |
| template_versions | id, template_id, version_no, payload_json, digest, provenance_json, validated_at; UQ(template_id,version_no), immutable |
| knowledge_preferences | singleton owner scope or per-project override (scope_key UQ), obsidian_opt_in DEFAULT 0, desired_mode(native/read_only/read_write), vault_binding_id nullable, config_revision |
| vault_bindings | id, approved_root_ref, relative_path, access_mode, health(disabled/not_configured/validating/connected/degraded/invalid), last_validated_at, last_sync_at, safe_error_code, enabled, config_revision; no absolute private path exposed to agent |
| vault_sync_items | id, vault_binding_id, note_id, external_relpath, last_synced_digest nullable, last_remote_digest nullable, last_synced_version_id, state, last_attempt_at, conflict_ref nullable; UQ(binding,external_relpath) |
| knowledge_notes | id, project_id nullable, scope, source_kind(native/imported/obsidian), relative_path nullable, title, status, current_version_id, last_synced_hash, conflict_state |
| knowledge_versions | id, note_id, version_no, markdown, digest, provenance_json, created_at, validated_at; UQ(note_id,version_no), immutable |
| history_entries | id, project_id, kind, ref_type, ref_id, source_sha, snapshot_digest, summary, occurred_at |
| agent_adapters | id, kind, transport, config_json (nonsecret), secret_ref nullable, enabled, config_revision, observed_version, capability_json, health, last_probe_at, safe_error_code |
| agents | id, name, role, adapter_type, adapter_id FK agent_adapters (nullable if unconfigured), model_config_json, instruction, enabled, max_concurrency, capability_json, identity_id, last_heartbeat, last_progress |
| agent_projects | agent_id, project_id, PK pair |
| skills (#184, migration 0021) | id, slug UQ, origin(builtin/imported/custom), category, enabled, current_revision, builtin_version, source_kind, source_ref (no secrets, no full local paths), created_at, updated_at |
| skill_revisions (#184) | skill_id, revision, title, description, skill_md (verbatim), digest (SHA-256 of package), has_scripts, file_count, total_bytes, source_revision, created_at; PK(skill_id,revision), immutable (UPDATE trigger), cascade-deleted with the skill |
| skill_files (#184) | skill_id, revision, path, size, sha256, is_script, content BLOB; PK(skill_id,revision,path), immutable, bounded (≤64 files, ≤256 KiB each, ≤2 MiB per package) |
| skill_legacy_migrations (#184) | draft_id, skill_id: one-time carry-over of old `automation_drafts` skills |
| crew_members (#186, migration 0022) | id, name, role, avatar, description, responsibilities, objectives, instructions, enabled, engine_integration_id → integrations (SET NULL), brain_mode(none/integration/engine_managed), brain_integration_id → integrations (SET NULL), brain_model, manager_id → crew_members (RESTRICT, CHECK ≠ id, acyclic trigger), recruited_by (RESTRICT), duplicated_from, creation_source(human/crew_recruited/duplicated), created_by_kind/id, archived_at, row_version, created_at, updated_at. Stores references only: no credentials and no copy of SKILL.md |
| crew_members.report_channel_integration_id (#186, migration 0023) | Nullable reference → integrations (SET NULL) to a notification channel instance (telegram/discord/email/webhooks, enabled and opted in to alerts); NULL = Notification In-app. Independent of manager_id. `role` is optional internal metadata (default `Crew Member`; the form no longer asks for it) |
| crew_member_skills (#186, migration 0022) | crew_id → crew_members (CASCADE), skill_id → skills (**RESTRICT**), pinned_revision, pinned_digest, assigned_by_kind/id, assigned_at; PK(crew_id, skill_id). Replaces the earlier `agent_skills` plan |

Crew activity is not a separate table: it is written to the existing append-only `audit_events` (scope `crew`, target = member id).
| workflows | id, name, scope_project_id, current_version_id, enabled, trigger_config_json |
| workflow_versions | id, workflow_id, version_no, graph_json, digest; UQ(workflow_id,version_no), immutable |
| workflow_runs | id, workflow_version_id, project_id, task_id nullable, state, correlation_id, started_at, ended_at |
| workflow_node_runs | id, workflow_run_id, node_key, attempt, state, checkpoint_id, result_json; UQ(run_id,node_key,attempt) |
| execution_runs | id, task_id, agent_id, workflow_run_id, attempt_no, state, adapter_id, adapter_config_revision, provider/model nullable, pinned_context_json, started_at, heartbeat_at, progress_at, ended_at, failure_code, correlation_id; UQ(task_id,attempt_no) |
| jobs | id, execution_run_id nullable, kind, payload_json, state, lease_owner, fence, lease_expires_at, next_attempt_at, deadline_at, attempts, max_attempts, dedupe_key UQ |
| checkpoints | id, execution_run_id, seq, fence, stage, redacted_state_json, digest, created_at; UQ(run_id,seq) |
| incidents | id, run_id, project_id, severity, classification, status, dedupe_key, opened_at, last_seen_at, closed_at |
| recovery_actions | id, incident_id, action, actor, checkpoint_id, result, created_at |
| provider_health | integration_id, model, state, consecutive_failures, open_until, updated_at; composite PK |
| usage_events | id, run_id, project_id, provider, model, request_id, input_tokens/output_tokens/cache_read/cache_write/reasoning nullable, cost_micros nullable, currency nullable, pricing_source, occurred_at; UQ(provider,request_id) or adapter deterministic key |
| budgets | id, scope_type, scope_id, period, limit_micros nullable, token_limit nullable, reserved_micros/tokens, policy, currency; prevent over-allocation |
| budget_reservations | id, budget_id, run_id, operation_key UQ, reserved_amount, reserved_tokens, expires_at, state |
| resource_samples | id, timestamp, subject, cpu_pct, rss_bytes, swap_bytes, disk_free_bytes, metrics_json; retention and aggregation |
| logs | id integer PK monotonic, correlation_id, project_id/run_id nullable, level, source, message_redacted, details_redacted_json, ts |
| events | sequence INTEGER PK, topic, project_id nullable, entity_id, redacted_payload_json, ts; durable SSE replay |
| audit_events | id, actor_type/id, scope, action, target, result, safe_diff_json, request_id, ts; append-only access-restricted |
| notifications | id, owner_id, project_id nullable, dedupe_key, severity, category, target_type/id, payload_json, read_at, archived_at, created_at |
| notification_deliveries | id, notification_id, channel, operation_key UQ, state, attempt_count, last_error |
| outbox | id, operation_key UQ, kind, payload_json, state, attempts, next_attempt_at, lease/fence, external_id; never raw secrets |
| webhook_inbox | provider, delivery_id, body_digest, received_at, state, attempt, safe_payload_json; composite PK |
| idempotency_keys | actor_id, scope, key, request_digest, response_ref/status, expires_at; composite PK |
| schema_migrations | SQLx-managed, do not hand-edit applied migrations |

FTS5 index scoped titles/body for validated notes, wiki, templates; synchronously update in transaction or explicit durable rebuild. Index FK columns, tasks(project_id,lane,priority,updated_at), jobs(state,next_attempt_at,lease_expires_at), execution_runs(agent_id,state), events(sequence), logs(project_id,ts,id), usage_events(project_id,occurred_at), sessions(expires_at), scm_prs(repo_id,head_sha). Use EXPLAIN QUERY PLAN before optimizing; no unbounded joins or giant blobs in rows.

## Critical transactions / conflicts
- Create project + local storage operation + audit/event atomically; idempotent manifest and directory create reconciled before marking local_ready; remote repository provisioning asynchronous, separate SCM state. Create task draft + provision op + audit/event atomically; durable issue creation external, then branch creation; no queue until both verified. Task idempotency key; external markers include task ID; reconcile before retry.
- Claim job UPDATE guarded by lease/fence; renew/complete only matching generation. Persist checkpoint with applied side-effect keys. Never hold transaction during network/model call.
- Approve draft: verify CAS + validation + digest, insert immutable version, update pointers and audit/event; deny UPDATE/DELETE approved rows at DB layer as feasible; restore copies to draft. Versions reference assets so GC cannot remove them.
- Approve PR: verify exactly current head/base, persist authorization; new commit/review request revokes in same operation. Merge handler checks refreshed provider status and expected SHA; ambiguous response reconciles. On confirmed merge: commit task completed with merge SHA, enqueue issue close and knowledge extraction, record evidence; retry closure separately. Duplicate webhook no duplicate effects.
- Password change/reset: update hash/auth_epoch + revoke sessions atomic; live streams close. Credentials encrypted with external key and explicit rotation.
- Blob upload temp→validate→atomic rename by digest→DB row; cleanup orphan after grace and reference scan; reject path traversal; no overwrite.
- State transitions/CAS invalid => 409 or 412; client refresh/compare, no last-write-wins for drafts.

## Migrations and recovery
Migration groups: 001 owner/config/audit/event; 002 project/repo/tasks/SCM/outbox; 003 docs/prototypes/blobs; 004 agent/workflow/jobs; 005 logs/usage/recovery/resource; 006 knowledge/template/notification/release and FTS; exact ordering adjusted to FK dependencies in Txx. Test fresh DB and upgrade from prior release; applied migration immutable; reversible via restore or forward corrective migration, never destructive down on live DB. Backup online via SQLite backup mechanism or quiesced checkpointed copy; include DB + referenced blobs + key material secured separately + schema/version/checksum manifest. Restore validates manifest and integrity in temp, owner approval, stop service, atomic swap, health check, rollback. Retention defaults proposed: logs 30d, events 7d, resource raw 7d/daily 90d, audit 365d, historical snapshots until owner-controlled deletion; keep active job/checkpoint refs. Store no vault, DB, live exports in Git. Include native knowledge and all project metadata/assets in consistent backups; vault binding metadata is not a backup of the external vault. Restore does not auto-connect or overwrite vault; revalidate owner scope. Additive migrations for adapter/knowledge binding can leave existing values native/disabled.
Reference: https://sqlite.org/wal.html

### Durable execution implementation (migration 003)

`execution_jobs` is the local durable queue used by the runtime. Its unique
`idempotency_key` prevents duplicate scheduling, `lease_owner` plus
`lease_expires_at` and a monotonically increasing `fence` protect ownership,
and `checkpoint_json` stores portable redacted progress between attempts.
Claims reclaim only expired leases; checkpoint, completion and failure writes
require both the current fence and an unexpired lease. `max_attempts`,
`next_attempt_at`, `deadline_at` and `budget_units` bound retries and impact.
`execution_event_dedup` records webhook/event keys once so replay cannot repeat
an external side effect. These invariants are exercised by restart, stale-lease,
retry-bound and duplicate-event tests in `crewbit-store`.

## Local / external state invariants (1.1)
Project local storage and SCM state independent and durable; local_ready permits manual planning but not coding dispatch. No repository record required for local draft; remote ID created only after confirmed external effect. Unique operation keys prevent duplicate directory/repo/issue provision. Native note content/version/index canonical regardless of vault status. Opt-in default false and absence of binding is valid. Vault health updates must not mutate/delete native notes; disable/reconfigure increments config_revision and cancels/fences old sync jobs. Outbound sync requires read_write, connected and matching current revision/base digest; reconcile before retry. Mark stale import provenance safely. No external identity or runtime required for schema migration, auth bootstrap or core readiness. Agent adapter optional, not a seeded mandatory Hermes foreign key; dispatch pins actual compatible adapter config and lease.

## GitHub connection and co-author attribution (1.3, additive migration)
| Table | Minimum columns / constraints |
|---|---|
| github_connections | id, integration_id FK, mode CHECK(supervised/scoped_token/own_app), github_repo_id, authenticated_actor_id/login/type, app_id/install_id nullable for own_app only, granted_scopes_json, secret_ref nullable (protected separate read or automation credential; owner CLI session never stored), expiry nullable, config_revision, health, verified_at, revoked_at; UQ(integration_id,github_repo_id); disconnected = no active connection |
| attribution_identities | id, display_name, github_login, github_user_id, public_email, profile_url, identity_revision UQ, manifest_digest, release_provenance, verification_state, verified_at; immutable trusted revision, no fake default or secret |
| attribution_preferences | repo_id PK FK, enabled DEFAULT 0, identity_id FK nullable, consent_actor_id nullable, consent_at, consent_revision, updated_at; opt-in iff verified official identity and owner consent; no automatic enables after backup/rebind |
| scm_commit_attributions | id, repo_id FK, task_id FK nullable, run_id FK nullable, connection_id FK nullable, connection_revision, consent_revision, identity_id FK nullable, commit_sha, message_digest, actual_author/committer fields, observed_primary_author_id/login nullable, authenticated_actor_type/id, author_state, crewbit_trailer_state, linked_author_state, omission_reason nullable, source_ref, checked_at; UQ(repo_id,commit_sha); immutable commit/consent provenance, append observation via audit |
| scm_commit_coauthors | commit_attribution_id FK, ordinal, display_name, public_email_or_redacted_ref, expected_github_user_id nullable, observed_github_user_id/login nullable, association_state, evidence_ref; UQ(commit_attribution_id,ordinal); dedup verified identities; no private email exposed outside approved Git history |
| scm_release_attribution | id, release_id FK, original_commit_sha, resulting_commit_sha nullable, default_ref/default_head_sha, reachability_state, trailer_state, linked_author_state, checked_at, evidence_ref; UQ(release_id,original_commit_sha) |
| scm_contributor_observations | id, repo_id FK, github_user_id, default_head_sha, api_status, sidebar_status, observed_by nullable, evidence_ref nullable, observed_at; index(repo_id,github_user_id,observed_at); separate API and owner observation |

No raw token, JWT, private key, official contributor credential or owner release credential in rows, events, exports/outbox. Mode changes/revoke increment revision and fence queued effects; opt-out/identity change increments consent revision, rebuild only uncommitted candidates, never rewrite pushed history. Store expected vs observed coauthor association separately; exact remote SHA/message and linked account verification distinct from Contributors count. Rebind requires fresh owner scope/consent; restore does not silently enable. Existing earlier spec repositories migrate unverified/disconnected, identity pending and consent OFF; if actual v1.2 schema already exists, do not edit applied migrations or touch history; add forward migration, preserve old actor/author evidence, retire unsupported official connection mode and require owner reconnect. No broker config/token acquisition or fake old attribution backfill. Native data backups independent of GitHub/identity secrets.

## T07 PRD and Wiki persistence

Migration 004 adds one project-scoped `prd_documents` row and immutable
`prd_versions` snapshots. Approval is compare-and-set against the current
version, so an older draft cannot be approved after a newer revision. Wiki
Codebase content uses native `knowledge_notes` and immutable
`knowledge_versions` with project-scoped FTS5 search. Markdown is validated
before persistence; external vaults and agents are not required.

## T08 roadmap persistence

Migration `0005_roadmap_tasks.sql` adds project-scoped `roadmap_milestones`, `roadmap_tasks`, `task_dependencies`, and `task_revisions`. Dependency edges are cycle-checked before insertion. Existing `provision_operations.operation_key` remains the idempotency ledger for retryable external issue/branch provisioning.

## T09 SCM workflow persistence

Migration `0006_scm_workflow.sql` adds verified SCM connection metadata, explicit attribution consent, and development-only pull-request request records. These are local read-model/intent records; external GitHub effects require a separately authorized supervised or scoped SCM actor and current-head reconciliation.

## T10 prototype persistence

Migration `0007_prototypes.sql` adds stable project-scoped prototype pages, mutable drafts with revisions, and immutable digest-backed snapshots.

### 0008 — PRD schema metadata

SQLx runs the idempotent metadata table creation transactionally. No historical rows or hashes are rewritten. Absence of metadata denotes schema 1. New immutable versions, schema-2 metadata (source legacy ID and retained JSON) and current draft pointer commit together. The new content digest covers the schema-2 domain, canonical sections JSON and preserved JSON. Approval updates the exact snapshot and document atomically. Back up before upgrades; retain the side table on rollback and do not allow a legacy writer to modify schema-2 documents.

### 0009 — Roadmap publication

Existing milestone IDs and task links remain canonical. Optional roadmap_details
adds scheduling, owner label, predecessor, requirement and acceptance fields.
roadmap_publications stores immutable per-project snapshots (including task
IDs) linked to approved PRD versions. Single-writer transactions validate the
current plan before editing. Back up first; retain both tables and stop legacy
writers on rollback. Existing milestones require details before publication.

Migration 0013 preserves the original queue counter as checkpoint_units;
budget_units still limits that counter. The new nullable consumed_units
records billed token cost in millionths of cost_currency. Bind the job to
a project with ExecutionRepository::bind_project in its enqueue transaction.
Only linked usage_events increment a job. No reports, missing prices or mixed
currencies yield NULL. Owner imports and provider observations share one
(provider, request_id) key. Legacy checkpoints are not billing evidence.
Do not downgrade to a binary that writes consumed_units from checkpoints;
use a forward correction or restore a consistent pre-upgrade backup.

0014 records scoped job inserts, initial project binding and status/attempt
changes atomically. No historical backfill, payload, checkpoint, error or
worker text is copied. Log retention is not yet automated; account for growth
when sizing backups. Use a forward migration for corrections.

0015 stores read and archive flags by execution log sequence; missing flags
mean unread and unarchived. Purging a source log also removes its flags.
The ui.appearance settings key contains only theme and locale; revision
checks and writes occur in one statement.

T20 (migrations 0016 → 0017) implements `integrations` as **instances**: `id` is the primary key and `kind` is no longer unique. Decision: one row per kind would block several providers of the same protocol (e.g. an Anthropic-compatible gateway plus a direct one) and several MCP/webhook receivers, so multi-instance kinds (`adapter`, `mcp`, `anthropic`, `openai`, `custom-model`, `github`, `telegram`, `discord`, `webhooks`) get `int_<uuid>` ids, while `hermes`, the CLI runtimes (`open_code`, `codex`, `claude_code`), `obsidian` and `email` stay single-instance with `id = kind` (cardinality is `multiple` in `crates/crewbit-server/src/integrations/catalog.rs`, which is authoritative; Local Markdown and In-app are built in and have no row) (the ids written by 0016 are preserved). 0017 rebuilds the table (SQLite cannot drop a UNIQUE constraint), copies every 0016 row, and maps the old `connected` status of a CLI to `detected` because `--version` never proved authentication, capability or execution readiness (covered by `migration_0017_preserves_integration_rows_from_0016`). New columns: `name`, `config_json` (non-secret, ≤8 KiB, validated per kind), `secret_ref` (FK to `secret_refs`, `ON DELETE SET NULL`), `details_json` (verification tiers), `consecutive_failures`, `next_retry_at` (exponential backoff gate). `status` is `disabled|unknown|detected|connected|unavailable`; `config_revision` is bumped by every configuration change and fences in-flight probes.

Credential store: a credential is one `secret_refs` row holding `ciphertext` (`0x01` format byte ‖ XChaCha20-Poly1305 ciphertext+tag), a random 24-byte `nonce` per write, `key_version` and `row_version`. The associated data binds format byte, secret id and row version, so a row cannot be swapped with another secret or rolled back to older ciphertext. The 32-byte master key is **not in SQLite**: it is a separate hex file (`CREWBIT_MASTER_KEY_FILE`, mode 0600, regular file, owner-only) generated from the OS CSPRNG only while the vault is empty. If encrypted credentials exist and the key file is missing, unreadable, malformed or group/world accessible the store fails closed (API reports `SECRET_STORE_UNAVAILABLE`) and never creates a replacement key. Replacing a credential requires the current `secret_version`; stale writers get 409.

Backup/recovery contract (for T21): back up the SQLite database and the master key file **separately**; a database backup without the key restores everything except the ability to decrypt stored credentials, and losing the key file makes stored credentials permanently unrecoverable (re-enter them; nothing else is lost). Never place the key file inside the database backup, an image, or version control.

T20 (migration 0018) adds `notifications` (in-app alert centre): `id`, `kind`, `severity` (`info|warning|error`), `entity_id`, `summary` (≤300 chars, control characters stripped), `created_at`, `read_at`; indexed by `created_at DESC` and a partial unread index; the newest 500 rows are kept. Migration 0019 (UAT-03, #168) adds `occurrences` (default 1), `last_at` and `resolved_at`, plus a partial index on open alerts: a repeat of an open alert (same kind, integration and summary) increments `occurrences` and `last_at` and marks it unread again instead of inserting; recovery, disabling or removing the integration sets `resolved_at` (and `read_at`); the 500-row bound counts by last occurrence. Obsidian notes reuse `knowledge_notes` / `knowledge_versions` / `knowledge_fts` with `source_kind='obsidian'`, `scope='obsidian'`, `relative_path`, `last_synced_hash` and `status` `active|removed` (nothing is deleted when a file vanishes).

Migration 0020 (#22) adds `integration_models(integration_id FK ON DELETE CASCADE, position, model_id 1–200 chars)`, written by the server after each successful Brain discovery (all identifiers verbatim, at most 5000 per instance; the count and a `models_truncated` flag stay in `details_json`, which is capped at 16 KiB by 0017 and carries only the first 50). `GET /api/v1/integrations/{id}/models?q=&limit=` searches it (case-insensitive substring, ≤100 per page).

| crew_members fallback columns (#186, migration 0024) | `fallback_enabled` (0/1, default 0), `fallback_brain_integration_id → integrations (SET NULL)`, `fallback_model`. One explicit pair today; an ordered chain would be a child table later. `brain_mode` is derived; `engine_managed` exists only on legacy rows |

Migration 0025 (#186) adds `crew_executions` (1:1 with `execution_jobs` via `job_id`; Crew/Engine/Brain/Model attribution as id snapshots without FKs; `state` queued|running|completed|failed|cancelled|interrupted; limits; cumulative `provider_requests`/`input_tokens`/`output_tokens` with `usage_basis` measured|partial|unavailable; `side_effects`; project FK RESTRICT) and `crew_execution_events` (append-only: update/delete are aborted by triggers). Token usage is also written to the existing project-scoped `usage_events` (cost NULL: no pricing source).

Migration 0026 (#186) adds `crew_policy` (singleton: `autonomy_enabled` default 0, `max_crew_members` 25, `max_recruits_per_day` 3, `max_depth` 2, JSON allow-lists for engines/brains/models/skills default `[]`, `row_version`), `crew_grants` (per Crew, FK cascade; recruit/knowledge_write/skill_write/report default 0) and `crew_operations` (idempotency/audit ledger, UNIQUE(execution_id, op_key), outcome pending|ok|rejected|failed, result JSON, execution FK RESTRICT).

Migration 0028 (#207, Slice 1) adds `crew_schedules` (one optional row per Crew Member, FK cascade; no row means Manual with no schedule; `mode` manual|scheduled|autonomous default manual; `enabled`, `paused`/`paused_at`; IANA `time_zone`; `all_day`; `days` bitmask Mon=bit 0..Sun=bit 6; `start_minute`/`end_minute` 0–1439 (end <= start is overnight); `outside_behavior` only `finish_running`; `heartbeat_enabled` default 0 and `heartbeat_interval_s` restricted to the eight presets 300…86400; `row_version`; CHECKs forbid no working day without 24/7, equal start and end without 24/7, and Heartbeat on a Manual member) and `crew_schedule_events` (owner configure/pause/resume decisions; newest 200 per member, pruned in the writing transaction). Retention policy for Heartbeat telemetry is defined with the scheduler in Slice 2.

Migration 0029 (#207, Slice 2) adds the scheduler tables. `roadmap_tasks` gains `assignee_crew_id` (FK `crew_members` ON DELETE SET NULL), `claim_intent_id` and `claimed_at`. `crew_auto_policy` (PK `crew_id`, cascade): `authorized`, `projects_json`, `priorities_json`, `allow_unassigned`, `allow_events`, per-execution limits and per-period budgets (all range-CHECKed), `revision` (bumped on every save), `row_version`, `revoked_at`. `scheduler_settings` is a single row (`id = 1`) holding the global `paused` switch. `crew_dispatch_intents` (one per dispatch attempt; `state` pending|dispatched|failed|abandoned; unique `idempotency_key`; partial unique indexes allow one pending intent per Crew and one open intent per task). `crew_budget_ledger` (reserved|settled|released rows per intent and period; sums exclude released). `crew_heartbeat_state` (one row per evaluated member) and `crew_heartbeat_events` (outcome CHECK list; newest 200 per member). `crew_execution_origins` (PK `execution_id` → `crew_executions`, RESTRICT; `UPDATE`/`DELETE` abort via trigger). Only the owner API and the scheduler write these; there is no Crew-facing route. Rollback: the migration is additive; the previous binary ignores the new columns and tables (a Slice 1 binary never dispatches).

Migration 0030 (#207, Slice 3b) adds `task_progress` (PK `task_id` → `roadmap_tasks`, cascade; `revision`, `checkpoint_revision` ≤ `revision`, `requirements_digest`, `continuation` CHECK set, `end_reason`, JSON columns with length CHECKs: steps ≤60 KB, next action ≤500 chars) and `task_progress_revisions` (autoincrement id, UNIQUE `(task_id, revision)`, `boundary` CHECK set, `actor`, `execution_id`, `snapshot_json` ≤100 KB; a `BEFORE UPDATE` trigger makes rows immutable; a unique partial index allows one `execution_end` revision per execution). **Retention:** revisions are never rewritten or pruned automatically (they are the audit trail and the checkpoint); size is bounded per row (measured ≈3.5 KB per revision for a 20-step Task) and growth is one row per report/boundary, so a routine Heartbeat that finds no work writes nothing. Deleting a Task removes its progress. Rollback: additive; the previous binary ignores both tables and falls back to the old completed ⇒ review behaviour.

Migration 0031 (#207, Slice 3b corrective) adds `task_budget` (PK `task_id` → `roadmap_tasks`, cascade; range-CHECKed owner limits, `row_version`, `set_by`) and `task_budget_audit` (immutable owner decisions, before/after JSON). Usage is not stored: it is derived from `crew_executions` so there is a single accounting record. Rollback: additive; the previous binary ignores both tables (and has no cumulative Task limit).

## Slice 3c (#207)
No migration. Latest remains `0031_task_budget.sql`. Reads added: a single-revision read and an `execution_id` filter on `task_progress_revisions` (existing index `(task_id, revision)` plus a scan bounded by the 100-row page), one grouped read over `roadmap_tasks LEFT JOIN task_progress` for Crew Health, and the same join for the assigned-work summary. `GET progress` no longer writes.

Migration 0032 (#216, additive) adds `recruitment_requests` (status pending|approved|rejected|cancelled, `revision`, profile/proposed-skills/tools/knowledge/evidence/owner-config JSON, `name_key`, `profile_digest`, decision fields, `resulting_crew_id` SET NULL; CHECKs tie `resulting_crew_id` to `approved` and `decided_at` to non-pending; unique partial indexes for one pending request per name/profile and one Crew per request), `recruitment_request_tasks` (request ↔ Task blocker link) and `recruitment_request_events` (append-only, immutable trigger). Rollback: tables are additive and unreferenced by older binaries; an older binary ignores them (it would also still contain the removed direct-recruitment path, so do not run it with autonomy enabled).

Migration 0032 (#216, corrective): `recruitment_requests.applied_config_json` (what approval applied, written in the approval transaction), `recruitment_requests.wake_pending` (durable scheduler-wake intent committed with a decision, cleared after delivery; partial index `recruitment_wake_pending`), and a **fail-closed statement revoking every existing `crew_grants.recruit`** so an older binary cannot recreate direct recruitment for previously granted Crew (see ARCHITECTURE.md, rollback). Notification ids for recruitment are deterministic (`ntf_<request id>`, `ntf_dec_<request id>`) so repeats are `INSERT OR IGNORE` no-ops.

## 0033: Crew reports (#216, Slice C)

Additive. `crew_reports` (unique `dedupe_key`, historical recipient, bounded `body_json`), `crew_report_audience` (ancestor snapshot), `crew_report_deliveries` (transport evidence), `crew_report_policy` (delivery preferences, `row_version`) and `crew_report_state.since` (watermark: no history before the upgrade is reported). Adds indexes on `crew_executions(finished_at)` and `crew_budget_ledger(period_end)`. Manager and executive consolidations are not stored. Reports are retained indefinitely. Do not edit the migration after release; an older binary ignores these tables.

## Migration 0034: Project Discovery (#226)
Additive. `discovery_sessions`, `discovery_messages` (immutable), `discovery_briefs` (every revision; at most one `current` and one `proposed`), `discovery_turns`, `discovery_turn_events` (append-only), `discovery_budget_audit`. Deleting a draft removes messages and briefs; turn, event and audit rows stay. Discovery usage is on `discovery_turns`, not `usage_events` (which requires a Project), so it is counted once. Rollback: an older binary ignores the tables; the database is not downgraded.

## Migration 0035: Project provisioning (#226)
Additive. `project_provisionings` has one row per provisioned discovery draft: `session_id` (primary key) and unique `project_id`, both `ON DELETE RESTRICT`, confirmed brief revision and plan digest, Crew/Skill/starting-point/provenance snapshots, and repository action, state (`none`, `pending`, `running`, `linked`, `failed`, `unknown`, `review`, `skipped`), error and verified facts. State changes are compare-and-swap. A provisioned draft cannot be changed or deleted. Rollback: an older binary ignores the table; created Projects stay ordinary Projects, but their drafts become editable again in that binary.

## 0036: Notification delivery (#23)
Additive. `notification_outbox` holds external messages waiting for quiet hours or a digest (`state` pending|sent|failed|skipped, unique pending `(channel_id, kind, body)`, newest 500). Preferences are the `notifications.preferences` settings row; the configuration backup is the `configuration.backup` row. Backup and restore follow DEPLOYMENT.md. Rollback: an older binary ignores the table and sends immediately; held messages are not sent by it.
