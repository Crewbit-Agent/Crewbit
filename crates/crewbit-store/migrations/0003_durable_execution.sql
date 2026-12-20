-- Migration 003: durable execution jobs, portable checkpoints and replay-safe
-- event deduplication.  All values are local metadata; payloads must be
-- redacted by callers before persistence.

CREATE TABLE IF NOT EXISTS execution_jobs (
    id TEXT PRIMARY KEY,
    idempotency_key TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL,
    payload_json TEXT NOT NULL CHECK (json_valid(payload_json) = 1),
    status TEXT NOT NULL CHECK (status IN ('queued','running','succeeded','failed','paused')),
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    max_attempts INTEGER NOT NULL CHECK (max_attempts BETWEEN 1 AND 100),
    next_attempt_at INTEGER,
    lease_owner TEXT,
    lease_expires_at INTEGER,
    fence INTEGER NOT NULL DEFAULT 0,
    checkpoint_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(checkpoint_json) = 1),
    deadline_at INTEGER,
    budget_units INTEGER CHECK (budget_units IS NULL OR budget_units >= 0),
    consumed_units INTEGER NOT NULL DEFAULT 0 CHECK (consumed_units >= 0),
    last_error TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_execution_jobs_claim
    ON execution_jobs(status, kind, next_attempt_at, lease_expires_at, created_at);

CREATE TABLE IF NOT EXISTS execution_event_dedup (
    event_key TEXT PRIMARY KEY,
    job_id TEXT REFERENCES execution_jobs(id) ON DELETE SET NULL,
    recorded_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS execution_circuit_breakers (
    kind TEXT PRIMARY KEY,
    consecutive_failures INTEGER NOT NULL DEFAULT 0 CHECK (consecutive_failures >= 0),
    opened_until INTEGER,
    updated_at INTEGER NOT NULL
);
