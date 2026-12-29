-- Crew recruitment approval (#216, Slice A). A Crew Member can only PROPOSE a colleague; the owner decides, configures
-- Engine/Brain/Model and creates the member in one transaction. A pending request is not a Crew Member and creates no
-- placeholder. Additive: existing Crew Members, grants, policy and recruitment history are untouched. A legacy
-- `recruit` grant now authorises submitting proposals only (the direct-creation service no longer exists).
CREATE TABLE recruitment_requests (
    id TEXT PRIMARY KEY,
    recruiter_crew_id TEXT NOT NULL REFERENCES crew_members(id) ON DELETE RESTRICT,
    execution_id TEXT NOT NULL REFERENCES crew_executions(id) ON DELETE RESTRICT,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE RESTRICT,
    status TEXT NOT NULL CHECK (status IN ('pending','approved','rejected','cancelled')),
    -- bumped by every owner edit; every owner decision must quote it (stale approvals are refused)
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1),
    -- functional profile proposed by the Crew (and editable by the owner): name, role, description, responsibilities,
    -- objectives, instructions, expected contribution/deliverables, consequences if declined, task dependencies
    profile_json TEXT NOT NULL CHECK (json_valid(profile_json) = 1 AND length(profile_json) <= 24000),
    justification TEXT NOT NULL CHECK (length(justification) BETWEEN 10 AND 2000),
    assessment TEXT NOT NULL CHECK (length(assessment) BETWEEN 10 AND 2000),
    proposed_skills_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(proposed_skills_json) = 1 AND length(proposed_skills_json) <= 8000),
    proposed_tools_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(proposed_tools_json) = 1 AND length(proposed_tools_json) <= 8000),
    proposed_knowledge_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(proposed_knowledge_json) = 1 AND length(proposed_knowledge_json) <= 8000),
    proposed_manager_id TEXT,
    -- staffing-gap evidence derived by the backend from persisted Crew/Task rows (never supplied by the Model)
    evidence_json TEXT NOT NULL CHECK (json_valid(evidence_json) = 1 AND length(evidence_json) <= 12000),
    -- owner-controlled configuration (Engine, Brain, Model, fallback, report channel, final Skills, grants): never
    -- written from an execution token; credentials never appear here (references to integration ids only)
    owner_config_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(owner_config_json) = 1 AND length(owner_config_json) <= 8000),
    -- lower(trim(name)) and a digest of the normalised responsibilities: duplicate detection (pending and rejected)
    name_key TEXT NOT NULL,
    profile_digest TEXT NOT NULL,
    failure_code TEXT CHECK (failure_code IS NULL OR length(failure_code) <= 80),
    failure_at INTEGER,
    decision_reason TEXT CHECK (decision_reason IS NULL OR length(decision_reason) <= 1000),
    decided_at INTEGER,
    decided_by TEXT CHECK (decided_by IS NULL OR length(decided_by) <= 80),
    resulting_crew_id TEXT REFERENCES crew_members(id) ON DELETE SET NULL,
    -- exactly what the approval applied, and what it did not (see the configuration contract); written in the approval transaction
    applied_config_json TEXT CHECK (applied_config_json IS NULL OR (json_valid(applied_config_json) = 1 AND length(applied_config_json) <= 16000)),
    -- durable intent: set in the same transaction as the decision, cleared once the recruiter's scheduler was told; a
    -- restart re-delivers any wake that was lost between the commit and the call (no polling, no Engine involved)
    wake_pending INTEGER NOT NULL DEFAULT 0 CHECK (wake_pending IN (0,1)),
    correlation_id TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    CHECK (resulting_crew_id IS NULL OR status = 'approved'),
    CHECK ((status = 'pending') = (decided_at IS NULL))
);
-- At most one live request per name / per set of duties, workspace-wide; at most one Crew Member per request.
CREATE UNIQUE INDEX recruitment_pending_name ON recruitment_requests(name_key) WHERE status = 'pending';
CREATE UNIQUE INDEX recruitment_pending_profile ON recruitment_requests(profile_digest) WHERE status = 'pending';
CREATE UNIQUE INDEX recruitment_one_crew_per_request ON recruitment_requests(resulting_crew_id) WHERE resulting_crew_id IS NOT NULL;
CREATE INDEX recruitment_by_created ON recruitment_requests(created_at DESC, id DESC);
CREATE INDEX recruitment_by_status ON recruitment_requests(status, created_at DESC, id);
CREATE INDEX recruitment_by_recruiter ON recruitment_requests(recruiter_crew_id, created_at DESC);
CREATE INDEX recruitment_by_digest ON recruitment_requests(profile_digest, status);
CREATE INDEX recruitment_wake_pending ON recruitment_requests(id) WHERE wake_pending = 1;

-- The Task(s) a request is a dependency of. While one is pending the Task is not continuable (RECRUITMENT_PENDING);
-- a decision only lifts that: it never completes the Task, discards its progress or starts anything.
CREATE TABLE recruitment_request_tasks (
    request_id TEXT NOT NULL REFERENCES recruitment_requests(id) ON DELETE CASCADE,
    task_id TEXT NOT NULL REFERENCES roadmap_tasks(id) ON DELETE CASCADE,
    reason TEXT NOT NULL CHECK (length(reason) <= 500),
    PRIMARY KEY (request_id, task_id)
);
CREATE INDEX recruitment_tasks_by_task ON recruitment_request_tasks(task_id);

-- Append-only history of what happened to a request (who, when, which revision). Bounded per request by the service.
CREATE TABLE recruitment_request_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    request_id TEXT NOT NULL REFERENCES recruitment_requests(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    event TEXT NOT NULL CHECK (event IN ('proposed','edited','approval_failed','approved','rejected','cancelled')),
    actor_kind TEXT NOT NULL CHECK (actor_kind IN ('crew','owner')),
    actor_id TEXT NOT NULL,
    detail_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(detail_json) = 1 AND length(detail_json) <= 4000),
    created_at INTEGER NOT NULL
);
CREATE INDEX recruitment_events_by_request ON recruitment_request_events(request_id, id);
CREATE TRIGGER recruitment_events_immutable BEFORE UPDATE ON recruitment_request_events
BEGIN SELECT RAISE(ABORT, 'recruitment history is immutable'); END;

-- Rollback safety. An older binary still contains the removed direct-recruitment service, which creates a Crew Member
-- as soon as a Crew holds a `recruit` grant. Every existing recruit grant is therefore revoked here (fail closed); the
-- owner re-grants it deliberately, and in this version it only authorises proposals. Before any downgrade the owner
-- must keep every `recruit` grant off (or `crew_policy.autonomy_enabled` off); see ARCHITECTURE.md.
UPDATE crew_grants SET recruit = 0, updated_at = CAST(strftime('%s','now') AS INTEGER) * 1000 WHERE recruit = 1;
