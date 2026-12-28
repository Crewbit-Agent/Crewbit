-- Crew autonomy governance (#186, Slice 3). Deny by default: nothing here is granted until the owner sets it.
-- One workspace policy row, per-Crew capability grants (never inherited, never granted by a name/title/Skill) and an
-- append-only ledger of autonomous operations that doubles as the idempotency/duplicate-prevention record.
CREATE TABLE crew_policy (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    autonomy_enabled INTEGER NOT NULL DEFAULT 0 CHECK (autonomy_enabled IN (0,1)),
    max_crew_members INTEGER NOT NULL DEFAULT 25 CHECK (max_crew_members BETWEEN 1 AND 500),
    max_recruits_per_day INTEGER NOT NULL DEFAULT 3 CHECK (max_recruits_per_day BETWEEN 0 AND 100),
    max_depth INTEGER NOT NULL DEFAULT 2 CHECK (max_depth BETWEEN 0 AND 6),
    allowed_engines_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(allowed_engines_json) = 1),
    allowed_brains_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(allowed_brains_json) = 1),
    allowed_models_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(allowed_models_json) = 1),
    allowed_skills_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(allowed_skills_json) = 1),
    row_version INTEGER NOT NULL DEFAULT 1,
    updated_at INTEGER NOT NULL
);
INSERT INTO crew_policy(id, updated_at) VALUES (1, 0);

CREATE TABLE crew_grants (
    crew_id TEXT PRIMARY KEY REFERENCES crew_members(id) ON DELETE CASCADE,
    recruit INTEGER NOT NULL DEFAULT 0 CHECK (recruit IN (0,1)),
    knowledge_write INTEGER NOT NULL DEFAULT 0 CHECK (knowledge_write IN (0,1)),
    skill_write INTEGER NOT NULL DEFAULT 0 CHECK (skill_write IN (0,1)),
    report INTEGER NOT NULL DEFAULT 0 CHECK (report IN (0,1)),
    updated_at INTEGER NOT NULL
);

CREATE TABLE crew_operations (
    id TEXT PRIMARY KEY,
    execution_id TEXT NOT NULL REFERENCES crew_executions(id) ON DELETE RESTRICT,
    crew_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    op_key TEXT NOT NULL CHECK (length(op_key) BETWEEN 1 AND 100),
    op TEXT NOT NULL,
    target_type TEXT,
    target_id TEXT,
    revision TEXT,
    outcome TEXT NOT NULL CHECK (outcome IN ('pending','ok','rejected','failed')),
    code TEXT,
    result_json TEXT CHECK (result_json IS NULL OR json_valid(result_json) = 1),
    created_at INTEGER NOT NULL,
    UNIQUE (execution_id, op_key)
);
CREATE INDEX crew_ops_by_crew ON crew_operations(crew_id, created_at);
CREATE INDEX crew_ops_by_op ON crew_operations(op, outcome, created_at);
