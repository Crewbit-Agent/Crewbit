-- Crew Health & Recovery (#205). Recovery incidents are not a second history: an incident is a failed or interrupted
-- `crew_executions` row, classified from its recorded outcome code and events. This migration only adds
--   * `retry_of`: the new execution an owner-confirmed Retry creates points at the original, which is never modified;
--   * `crew_incident_reviews`: the owner's acknowledge / resolve decision (who, when, why), kept apart from the
--     immutable execution outcome so reviewing an incident can never rewrite what happened.
ALTER TABLE crew_executions ADD COLUMN retry_of TEXT REFERENCES crew_executions(id) ON DELETE RESTRICT;
CREATE INDEX crew_exec_retry_of ON crew_executions(retry_of) WHERE retry_of IS NOT NULL;

CREATE TABLE crew_incident_reviews (
    execution_id TEXT PRIMARY KEY REFERENCES crew_executions(id) ON DELETE RESTRICT,
    state TEXT NOT NULL CHECK (state IN ('acknowledged','resolved')),
    acknowledged_at INTEGER NOT NULL,
    acknowledged_by TEXT NOT NULL,
    resolved_at INTEGER,
    resolved_by TEXT,
    resolution_reason TEXT CHECK (resolution_reason IS NULL OR length(resolution_reason) <= 500),
    CHECK ((state = 'resolved') = (resolved_at IS NOT NULL AND resolved_by IS NOT NULL))
);
