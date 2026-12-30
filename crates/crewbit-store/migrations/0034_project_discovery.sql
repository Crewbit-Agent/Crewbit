-- Project Discovery (#226 Slice A): planning conversations with a Crew Member before any Project exists.
-- No Project or Task row is created for this. A turn is one real execution on the shared Hub / Engine runner / Brain
-- Gateway / `execution_jobs` lease; it has its own ledger because `crew_executions` is project-scoped, so the scheduler,
-- recovery and reporting never see it. The column names below match `crew_executions` where the meaning is the same.
CREATE TABLE discovery_sessions (
    id TEXT PRIMARY KEY,
    owner_id TEXT NOT NULL,
    crew_id TEXT NOT NULL,
    title TEXT NOT NULL,
    skill_ids_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(skill_ids_json) = 1),
    starting_point_json TEXT NOT NULL CHECK (json_valid(starting_point_json) = 1),
    repository_intent_json TEXT NOT NULL CHECK (json_valid(repository_intent_json) = 1),
    review_ready INTEGER NOT NULL DEFAULT 0 CHECK (review_ready IN (0,1)),
    conversation_revision INTEGER NOT NULL DEFAULT 0,
    brief_revision INTEGER NOT NULL DEFAULT 0,
    -- owner-controlled cumulative budget of this discovery (finite, never unlimited)
    max_turns INTEGER NOT NULL DEFAULT 40 CHECK (max_turns BETWEEN 1 AND 500),
    max_requests INTEGER NOT NULL DEFAULT 240 CHECK (max_requests BETWEEN 1 AND 10000),
    max_tokens INTEGER NOT NULL DEFAULT 600000 CHECK (max_tokens BETWEEN 1 AND 100000000),
    row_version INTEGER NOT NULL DEFAULT 1,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE INDEX discovery_sessions_owner ON discovery_sessions(owner_id, updated_at DESC, id);

-- Accounting and audit rows deliberately have no foreign key to the session: deleting a draft removes its content,
-- never the record of what was executed and used.
CREATE TABLE discovery_turns (
    id TEXT PRIMARY KEY,
    job_id TEXT NOT NULL UNIQUE REFERENCES execution_jobs(id) ON DELETE RESTRICT,
    session_id TEXT NOT NULL,
    message_seq INTEGER NOT NULL,
    intent TEXT NOT NULL CHECK (intent IN ('chat','brief')),
    crew_id TEXT NOT NULL,
    crew_name TEXT NOT NULL,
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
    max_duration_s INTEGER NOT NULL CHECK (max_duration_s BETWEEN 1 AND 3600),
    max_requests INTEGER NOT NULL CHECK (max_requests BETWEEN 1 AND 1000),
    max_tokens INTEGER NOT NULL CHECK (max_tokens BETWEEN 1 AND 100000000),
    max_fallbacks INTEGER NOT NULL CHECK (max_fallbacks BETWEEN 0 AND 3),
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
    finished_at INTEGER,
    retry_of TEXT
);
CREATE INDEX discovery_turns_session ON discovery_turns(session_id, created_at, id);
CREATE INDEX discovery_turns_active ON discovery_turns(state) WHERE state IN ('queued','running');

CREATE TABLE discovery_turn_events (
    sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    turn_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    detail_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(detail_json) = 1),
    occurred_at INTEGER NOT NULL
);
CREATE INDEX discovery_turn_events_turn ON discovery_turn_events(turn_id, sequence);
CREATE TRIGGER discovery_event_immutable BEFORE UPDATE ON discovery_turn_events BEGIN SELECT RAISE(ABORT,'immutable log'); END;
CREATE TRIGGER discovery_event_retain BEFORE DELETE ON discovery_turn_events BEGIN SELECT RAISE(ABORT,'immutable log'); END;

CREATE TABLE discovery_messages (
    session_id TEXT NOT NULL REFERENCES discovery_sessions(id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('owner','crew')),
    content TEXT NOT NULL,
    client_id TEXT,
    turn_id TEXT,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (session_id, seq)
);
CREATE UNIQUE INDEX discovery_messages_client ON discovery_messages(session_id, client_id) WHERE client_id IS NOT NULL;
CREATE TRIGGER discovery_message_immutable BEFORE UPDATE ON discovery_messages BEGIN SELECT RAISE(ABORT,'immutable message'); END;

-- Every brief revision is kept. 'current' is the brief; 'proposed' is a Crew suggestion awaiting the owner.
CREATE TABLE discovery_briefs (
    session_id TEXT NOT NULL REFERENCES discovery_sessions(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    source TEXT NOT NULL CHECK (source IN ('owner','crew')),
    status TEXT NOT NULL CHECK (status IN ('current','superseded','proposed','accepted','rejected')),
    base_revision INTEGER NOT NULL,
    body_json TEXT NOT NULL CHECK (json_valid(body_json) = 1),
    owner_sections_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(owner_sections_json) = 1),
    turn_id TEXT,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (session_id, revision)
);
CREATE UNIQUE INDEX discovery_brief_current ON discovery_briefs(session_id) WHERE status = 'current';
CREATE UNIQUE INDEX discovery_brief_proposed ON discovery_briefs(session_id) WHERE status = 'proposed';

CREATE TABLE discovery_budget_audit (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id TEXT NOT NULL,
    actor TEXT NOT NULL,
    before_json TEXT NOT NULL CHECK (json_valid(before_json) = 1),
    after_json TEXT NOT NULL CHECK (json_valid(after_json) = 1),
    created_at INTEGER NOT NULL
);
CREATE TRIGGER discovery_budget_audit_immutable BEFORE UPDATE ON discovery_budget_audit BEGIN SELECT RAISE(ABORT,'immutable audit'); END;
