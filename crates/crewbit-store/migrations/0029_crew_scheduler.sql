-- Scheduler & autonomous Heartbeat (#207, Slice 2). Everything here is opt-in per Crew Member: with no policy and no
-- assignment nothing is ever dispatched. Rows are written by explicit owner actions or by the single in-process
-- scheduler; a Crew Member has no route to any of them.

-- Task assignment and claim foundation. A task is dispatched to a Crew Member only when the owner assigned it (or, for
-- an Autonomous member whose policy allows it, when it is unassigned and in an allowed project). `claim_intent_id`
-- marks a task that is reserved for exactly one dispatch attempt; it is set and cleared in the same transaction that
-- creates / settles the intent, so two schedulers (or a scheduler and a manual action) can never both own a task.
ALTER TABLE roadmap_tasks ADD COLUMN assignee_crew_id TEXT REFERENCES crew_members(id) ON DELETE SET NULL;
ALTER TABLE roadmap_tasks ADD COLUMN claim_intent_id TEXT;
ALTER TABLE roadmap_tasks ADD COLUMN claimed_at INTEGER;
CREATE INDEX roadmap_tasks_assignee ON roadmap_tasks(assignee_crew_id, status) WHERE assignee_crew_id IS NOT NULL;

-- Owner authorization for AUTOMATIC execution. A mode never grants anything by itself.
CREATE TABLE crew_auto_policy (
    crew_id TEXT PRIMARY KEY REFERENCES crew_members(id) ON DELETE CASCADE,
    authorized INTEGER NOT NULL DEFAULT 0 CHECK (authorized IN (0,1)),
    projects_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(projects_json) = 1),
    priorities_json TEXT NOT NULL DEFAULT '["low","medium","high","critical"]' CHECK (json_valid(priorities_json) = 1),
    allow_unassigned INTEGER NOT NULL DEFAULT 0 CHECK (allow_unassigned IN (0,1)),
    allow_events INTEGER NOT NULL DEFAULT 1 CHECK (allow_events IN (0,1)),
    -- per execution
    max_duration_s INTEGER NOT NULL DEFAULT 600 CHECK (max_duration_s BETWEEN 1 AND 86400),
    max_requests INTEGER NOT NULL DEFAULT 30 CHECK (max_requests BETWEEN 1 AND 1000),
    max_tokens INTEGER NOT NULL DEFAULT 100000 CHECK (max_tokens BETWEEN 1 AND 100000000),
    max_fallbacks INTEGER NOT NULL DEFAULT 0 CHECK (max_fallbacks BETWEEN 0 AND 3),
    -- per working period (the Slice 1 period: the working window, or the local calendar day for 24/7)
    period_executions INTEGER NOT NULL DEFAULT 3 CHECK (period_executions BETWEEN 1 AND 1000),
    period_requests INTEGER NOT NULL DEFAULT 90 CHECK (period_requests BETWEEN 1 AND 100000),
    period_tokens INTEGER NOT NULL DEFAULT 300000 CHECK (period_tokens BETWEEN 1 AND 1000000000),
    period_fallbacks INTEGER NOT NULL DEFAULT 0 CHECK (period_fallbacks BETWEEN 0 AND 1000),
    -- bumped on every change that can widen or narrow what is allowed; recorded on each dispatch
    revision INTEGER NOT NULL DEFAULT 1,
    row_version INTEGER NOT NULL DEFAULT 1,
    revoked_at INTEGER,
    updated_at INTEGER NOT NULL
);

-- Global dispatch switch (one row). Individual pauses live on crew_schedules.
CREATE TABLE scheduler_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    paused INTEGER NOT NULL DEFAULT 0 CHECK (paused IN (0,1)),
    paused_at INTEGER,
    row_version INTEGER NOT NULL DEFAULT 1,
    updated_at INTEGER NOT NULL
);
INSERT INTO scheduler_settings(id,paused,updated_at) VALUES (1,0,0);

-- One row per dispatch attempt. Created in the same transaction as the task claim and the budget reservation; resolved
-- after the Execution Manager answered. `idempotency_key` is handed to the Execution Manager, so a crash between the
-- claim and the dispatch is reconciled by looking the execution up, never by dispatching twice.
CREATE TABLE crew_dispatch_intents (
    id TEXT PRIMARY KEY,
    crew_id TEXT NOT NULL REFERENCES crew_members(id) ON DELETE CASCADE,
    project_id TEXT NOT NULL,
    task_id TEXT NOT NULL,
    trigger TEXT NOT NULL CHECK (trigger IN ('heartbeat','event','schedule')),
    trigger_event TEXT,
    eval_id TEXT NOT NULL,
    policy_revision INTEGER NOT NULL,
    schedule_row_version INTEGER NOT NULL,
    idempotency_key TEXT NOT NULL UNIQUE,
    state TEXT NOT NULL CHECK (state IN ('pending','dispatched','failed','abandoned')),
    failure_code TEXT,
    execution_id TEXT,
    settled_at INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE UNIQUE INDEX crew_intent_one_pending_per_crew ON crew_dispatch_intents(crew_id) WHERE state = 'pending';
CREATE UNIQUE INDEX crew_intent_one_open_per_task ON crew_dispatch_intents(task_id) WHERE state IN ('pending','dispatched') AND settled_at IS NULL;
CREATE INDEX crew_intent_unsettled ON crew_dispatch_intents(state) WHERE settled_at IS NULL;

-- Budget ledger: a reservation is made in the claim transaction; it is released when no execution was created and
-- settled to the measured usage when one finished. Unmeasured usage keeps the reserved amount (unknown is never zero).
CREATE TABLE crew_budget_ledger (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    crew_id TEXT NOT NULL REFERENCES crew_members(id) ON DELETE CASCADE,
    period_start INTEGER NOT NULL,
    period_end INTEGER NOT NULL,
    intent_id TEXT NOT NULL UNIQUE REFERENCES crew_dispatch_intents(id) ON DELETE CASCADE,
    state TEXT NOT NULL CHECK (state IN ('reserved','settled','released')),
    executions INTEGER NOT NULL DEFAULT 1,
    requests INTEGER NOT NULL,
    tokens INTEGER NOT NULL,
    fallbacks INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    settled_at INTEGER
);
CREATE INDEX crew_budget_period ON crew_budget_ledger(crew_id, period_start);

-- Heartbeat state (one row per Crew Member that was ever evaluated) and bounded history.
CREATE TABLE crew_heartbeat_state (
    crew_id TEXT PRIMARY KEY REFERENCES crew_members(id) ON DELETE CASCADE,
    last_at INTEGER,
    next_due_at INTEGER,
    last_outcome TEXT,
    last_signal TEXT,
    evaluations INTEGER NOT NULL DEFAULT 0,
    consecutive_failures INTEGER NOT NULL DEFAULT 0,
    backoff_until INTEGER,
    blocked_code TEXT,
    last_execution_id TEXT,
    last_notified TEXT,
    updated_at INTEGER NOT NULL
);
CREATE TABLE crew_heartbeat_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    crew_id TEXT NOT NULL REFERENCES crew_members(id) ON DELETE CASCADE,
    eval_id TEXT NOT NULL,
    trigger TEXT NOT NULL,
    outcome TEXT NOT NULL CHECK (outcome IN ('no_work','outside_hours','schedule_paused','global_paused','crew_unavailable',
        'authorization_required','budget_exhausted','concurrency_limit','dispatched','dispatch_failed','backoff_active')),
    task_id TEXT,
    execution_id TEXT,
    detail_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(detail_json) = 1),
    occurred_at INTEGER NOT NULL
);
CREATE INDEX crew_heartbeat_by_crew ON crew_heartbeat_events(crew_id, id DESC);

-- Immutable attribution of an automatically dispatched execution. Manual executions have no row (= manual); a retry
-- is identified by crew_executions.retry_of. Configured and actual Brain/Model are on crew_executions itself.
CREATE TABLE crew_execution_origins (
    execution_id TEXT PRIMARY KEY REFERENCES crew_executions(id) ON DELETE RESTRICT,
    crew_id TEXT NOT NULL,
    origin TEXT NOT NULL CHECK (origin IN ('scheduled','heartbeat','event')),
    task_id TEXT NOT NULL,
    intent_id TEXT NOT NULL,
    eval_id TEXT NOT NULL,
    trigger_event TEXT,
    policy_revision INTEGER NOT NULL,
    schedule_row_version INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX crew_origin_by_crew ON crew_execution_origins(crew_id);
CREATE TRIGGER crew_origin_immutable BEFORE UPDATE ON crew_execution_origins BEGIN SELECT RAISE(ABORT,'immutable attribution'); END;
CREATE TRIGGER crew_origin_retain BEFORE DELETE ON crew_execution_origins BEGIN SELECT RAISE(ABORT,'immutable attribution'); END;
