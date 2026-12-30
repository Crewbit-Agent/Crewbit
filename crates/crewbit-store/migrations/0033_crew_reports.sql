-- Hierarchical Crew reporting (#216, Slice C). A report is a bounded, structured record built from persisted Crew,
-- Task, Execution, progress and recruitment rows: no Engine, no inference, no conversation or log copies. Manager and
-- executive reports are NOT stored: they are computed from these rows, over the audience recorded when each report was
-- made, so one execution is counted once however many levels read it and a later re-organisation rewrites nothing.
CREATE TABLE crew_reports (
    id TEXT PRIMARY KEY,
    -- one report per source event; rebuilding after a restart or a repeated call can never duplicate it
    dedupe_key TEXT NOT NULL UNIQUE,
    source TEXT NOT NULL CHECK (source IN ('execution','task','period','submitted','recruitment')),
    report_type TEXT NOT NULL CHECK (report_type IN ('progress','completion','shift_end','blocker','approval_request')),
    severity TEXT NOT NULL CHECK (severity IN ('info','warning','error')),
    author_crew_id TEXT NOT NULL,
    author_name TEXT NOT NULL,
    -- the organisational recipient at creation time (history is never rewritten)
    recipient_kind TEXT NOT NULL CHECK (recipient_kind IN ('owner','crew')),
    recipient_crew_id TEXT,
    recipient_name TEXT,
    routing TEXT NOT NULL CHECK (routing IN ('direct_manager','owner','manager_unavailable_held','manager_unavailable_escalated')),
    -- the author's top manager at creation time (the author when it reports to the owner)
    root_crew_id TEXT NOT NULL,
    project_id TEXT,
    task_id TEXT,
    execution_id TEXT,
    source_ref TEXT,
    progress_revision INTEGER,
    period_start INTEGER,
    period_end INTEGER,
    title TEXT NOT NULL CHECK (length(title) <= 200),
    body_json TEXT NOT NULL CHECK (json_valid(body_json) = 1 AND length(body_json) <= 32000),
    -- needs the owner regardless of the hierarchy
    escalation TEXT CHECK (escalation IS NULL OR length(escalation) <= 60),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1),
    acknowledged_at INTEGER,
    acknowledged_by TEXT CHECK (acknowledged_by IS NULL OR length(acknowledged_by) <= 80),
    -- set once the delivery policy was applied (restart-safe: nothing is announced twice)
    routed_at INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    CHECK ((recipient_kind = 'crew') = (recipient_crew_id IS NOT NULL))
);
CREATE INDEX crew_reports_recent ON crew_reports(created_at DESC, id DESC);
CREATE INDEX crew_reports_author ON crew_reports(author_crew_id, created_at DESC);
CREATE INDEX crew_reports_recipient ON crew_reports(recipient_crew_id, created_at DESC);
CREATE INDEX crew_reports_project ON crew_reports(project_id, created_at DESC);
CREATE INDEX crew_reports_task ON crew_reports(task_id, created_at DESC);
CREATE INDEX crew_reports_execution ON crew_reports(execution_id);
CREATE INDEX crew_reports_escalated ON crew_reports(created_at DESC) WHERE escalation IS NOT NULL;
CREATE INDEX crew_reports_unrouted ON crew_reports(created_at) WHERE routed_at IS NULL;

-- The report builder scans by these; both stay small range reads as history grows.
CREATE INDEX crew_exec_finished ON crew_executions(finished_at) WHERE finished_at IS NOT NULL;
CREATE INDEX crew_budget_period_end ON crew_budget_ledger(period_end);

-- Every manager above the author when the report was made: who may consolidate it.
CREATE TABLE crew_report_audience (
    report_id TEXT NOT NULL REFERENCES crew_reports(id) ON DELETE CASCADE,
    crew_id TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (report_id, crew_id)
);
CREATE INDEX crew_report_audience_crew ON crew_report_audience(crew_id, created_at DESC);

-- External delivery evidence only (the report itself is authoritative and already stored above).
CREATE TABLE crew_report_deliveries (
    report_id TEXT NOT NULL REFERENCES crew_reports(id) ON DELETE CASCADE,
    integration_id TEXT NOT NULL,
    transport TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('pending','delivered','failed','unavailable')),
    error_code TEXT CHECK (error_code IS NULL OR length(error_code) <= 60),
    attempted_at INTEGER,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (report_id, integration_id)
);

-- Owner preferences for DELIVERY of routine reports. Evidence is always kept, and safety escalations and approval
-- requests are not affected by any of these switches. No row = everything on, unavailable manager = hold.
CREATE TABLE crew_report_policy (
    crew_id TEXT PRIMARY KEY REFERENCES crew_members(id) ON DELETE CASCADE,
    on_completion INTEGER NOT NULL DEFAULT 1 CHECK (on_completion IN (0,1)),
    on_period_end INTEGER NOT NULL DEFAULT 1 CHECK (on_period_end IN (0,1)),
    on_progress INTEGER NOT NULL DEFAULT 0 CHECK (on_progress IN (0,1)),
    on_blocked INTEGER NOT NULL DEFAULT 1 CHECK (on_blocked IN (0,1)),
    on_failure INTEGER NOT NULL DEFAULT 1 CHECK (on_failure IN (0,1)),
    on_budget INTEGER NOT NULL DEFAULT 1 CHECK (on_budget IN (0,1)),
    manager_unavailable TEXT NOT NULL DEFAULT 'hold' CHECK (manager_unavailable IN ('hold','owner')),
    row_version INTEGER NOT NULL DEFAULT 1,
    updated_by TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

-- Reports are built for what happens from this upgrade on: old history is not announced or sent anywhere.
CREATE TABLE crew_report_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    since INTEGER NOT NULL
);
INSERT INTO crew_report_state(id, since) VALUES (1, CAST(strftime('%s','now') AS INTEGER) * 1000);
