-- Persistent Task continuity (#207, Slice 3b). A Task keeps one progress row; every change appends an immutable
-- revision. A revision IS the application-level checkpoint: there is no second checkpoint store. Nothing here is an
-- Engine/native checkpoint (RESUME_UNSUPPORTED is unchanged) and nothing stores prompts, conversations, reasoning or
-- credentials: only bounded, validated, structured fields and references to existing artifacts.
CREATE TABLE task_progress (
    task_id TEXT PRIMARY KEY REFERENCES roadmap_tasks(id) ON DELETE CASCADE,
    project_id TEXT NOT NULL,
    crew_id TEXT,
    revision INTEGER NOT NULL CHECK (revision >= 1),
    -- digest of the objective (title, description) and acceptance criteria this progress was recorded against
    requirements_digest TEXT NOT NULL,
    -- [{id,title,kind('criterion'|'step'),state('pending'|'claimed'|'verified'|'stale'|'invalidated'),evidence:[...],execution_id,at}]
    steps_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(steps_json) = 1 AND length(steps_json) <= 60000),
    current_step TEXT,
    last_completed_step TEXT,
    next_action TEXT CHECK (next_action IS NULL OR length(next_action) <= 500),
    blockers_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(blockers_json) = 1 AND length(blockers_json) <= 8000),
    decisions_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(decisions_json) = 1 AND length(decisions_json) <= 12000),
    artifacts_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(artifacts_json) = 1 AND length(artifacts_json) <= 16000),
    repo_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(repo_json) = 1 AND length(repo_json) <= 2000),
    -- the owner-visible decision about what may happen next
    continuation TEXT NOT NULL CHECK (continuation IN
        ('continuable','awaiting_verification','blocked','recovery_required','review_required','complete','unknown')),
    end_reason TEXT CHECK (end_reason IS NULL OR length(end_reason) <= 120),
    last_execution_id TEXT,
    executions_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(executions_json) = 1 AND length(executions_json) <= 4000),
    -- last revision written at a safe boundary (always <= revision); the one Continue Task starts from
    checkpoint_revision INTEGER NOT NULL CHECK (checkpoint_revision >= 1 AND checkpoint_revision <= revision),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE INDEX task_progress_continuation ON task_progress(continuation, updated_at);

CREATE TABLE task_progress_revisions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id TEXT NOT NULL REFERENCES roadmap_tasks(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK (revision >= 1),
    boundary TEXT NOT NULL CHECK (boundary IN
        ('init','report','verification','execution_end','requirements_change','owner','handoff','working_period','budget')),
    actor TEXT NOT NULL CHECK (length(actor) <= 80),
    execution_id TEXT,
    snapshot_json TEXT NOT NULL CHECK (json_valid(snapshot_json) = 1 AND length(snapshot_json) <= 100000),
    created_at INTEGER NOT NULL,
    UNIQUE (task_id, revision)
);
-- one execution_end checkpoint per execution: settlement is idempotent across restarts and duplicate notifications
CREATE UNIQUE INDEX task_progress_one_end_per_execution ON task_progress_revisions(execution_id) WHERE boundary = 'execution_end';
CREATE TRIGGER task_progress_revisions_immutable BEFORE UPDATE ON task_progress_revisions
BEGIN SELECT RAISE(ABORT, 'task progress revisions are immutable'); END;
