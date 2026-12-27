-- Crew execution foundation (#186). One row per owner-authorised Crew execution, 1:1 with a durable
-- `execution_jobs` row (lease, fence, checkpoint, idempotency and the project-scoped usage/log triggers are reused,
-- not duplicated). This table only adds what the job table cannot express: Crew / Engine / Brain / Model attribution and
-- the `cancelled` / `interrupted` outcomes. Ids of Crew Members and integrations are snapshots (no FK) so history
-- survives their deletion. No prompt text, credentials or provider payloads are stored.
CREATE TABLE crew_executions (
    id TEXT PRIMARY KEY,
    job_id TEXT NOT NULL UNIQUE REFERENCES execution_jobs(id) ON DELETE RESTRICT,
    crew_id TEXT NOT NULL,
    crew_name TEXT NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE RESTRICT,
    task_ref TEXT,
    engine_integration_id TEXT NOT NULL,
    engine_kind TEXT NOT NULL,
    brain_integration_id TEXT NOT NULL,
    model TEXT NOT NULL,
    fallback_enabled INTEGER NOT NULL DEFAULT 0 CHECK (fallback_enabled IN (0,1)),
    fallback_brain_integration_id TEXT,
    fallback_model TEXT,
    compat_state TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('queued','running','completed','failed','cancelled','interrupted')),
    outcome_code TEXT,
    -- limits (backend enforced)
    max_duration_s INTEGER NOT NULL CHECK (max_duration_s BETWEEN 1 AND 86400),
    max_requests INTEGER NOT NULL CHECK (max_requests BETWEEN 1 AND 1000),
    max_tokens INTEGER NOT NULL CHECK (max_tokens BETWEEN 1 AND 100000000),
    max_fallbacks INTEGER NOT NULL CHECK (max_fallbacks BETWEEN 0 AND 3),
    -- cumulative accounting across primary and fallback
    provider_requests INTEGER NOT NULL DEFAULT 0,
    input_tokens INTEGER NOT NULL DEFAULT 0,
    output_tokens INTEGER NOT NULL DEFAULT 0,
    usage_basis TEXT NOT NULL DEFAULT 'unavailable' CHECK (usage_basis IN ('measured','partial','unavailable')),
    fallback_used INTEGER NOT NULL DEFAULT 0,
    active_brain_integration_id TEXT,
    active_model TEXT,
    side_effects TEXT NOT NULL DEFAULT 'none' CHECK (side_effects IN ('none','possible')),
    requested_by TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    started_at INTEGER,
    finished_at INTEGER
);
CREATE INDEX crew_exec_crew ON crew_executions(crew_id, created_at);
CREATE INDEX crew_exec_state ON crew_executions(state);

CREATE TABLE crew_execution_events (
    sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    execution_id TEXT NOT NULL REFERENCES crew_executions(id) ON DELETE RESTRICT,
    crew_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    detail_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(detail_json) = 1),
    occurred_at INTEGER NOT NULL
);
CREATE INDEX crew_exec_events ON crew_execution_events(execution_id, sequence);
CREATE TRIGGER crew_exec_event_immutable BEFORE UPDATE ON crew_execution_events BEGIN
    SELECT RAISE(ABORT,'immutable log');
END;
CREATE TRIGGER crew_exec_event_retain BEFORE DELETE ON crew_execution_events BEGIN
    SELECT RAISE(ABORT,'immutable log');
END;
