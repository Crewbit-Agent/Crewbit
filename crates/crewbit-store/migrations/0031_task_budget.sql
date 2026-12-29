-- Owner-controlled cumulative per-Task budget (#207 Slice 3b corrective).
-- There is NO second accounting system: consumption is derived from `crew_executions` (the single record of what every
-- execution of the Task was allowed and actually used, whoever started it and whichever Crew, Engine, Brain or Model ran
-- it), so nothing resets on restart, failure, cancellation, fallback or a configuration change. This table only holds the
-- owner's LIMITS. A Task without a row gets a finite implicit default (see the repository); it is never unlimited and the
-- agent has no tool that can write here.
CREATE TABLE task_budget (
    task_id TEXT PRIMARY KEY REFERENCES roadmap_tasks(id) ON DELETE CASCADE,
    max_executions INTEGER NOT NULL CHECK (max_executions BETWEEN 1 AND 1000),
    max_requests INTEGER NOT NULL CHECK (max_requests BETWEEN 1 AND 1000000),
    max_tokens INTEGER NOT NULL CHECK (max_tokens BETWEEN 1 AND 1000000000),
    max_duration_s INTEGER NOT NULL CHECK (max_duration_s BETWEEN 1 AND 8640000),
    max_fallbacks INTEGER NOT NULL CHECK (max_fallbacks BETWEEN 0 AND 1000),
    row_version INTEGER NOT NULL DEFAULT 1,
    set_by TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
-- Budget changes are audit relevant: every owner decision is kept (who, when, old -> new).
CREATE TABLE task_budget_audit (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id TEXT NOT NULL,
    actor TEXT NOT NULL,
    before_json TEXT CHECK (before_json IS NULL OR json_valid(before_json) = 1),
    after_json TEXT NOT NULL CHECK (json_valid(after_json) = 1),
    created_at INTEGER NOT NULL
);
CREATE INDEX task_budget_audit_task ON task_budget_audit(task_id, id DESC);
CREATE TRIGGER task_budget_audit_immutable BEFORE UPDATE ON task_budget_audit BEGIN SELECT RAISE(ABORT,'immutable audit'); END;
