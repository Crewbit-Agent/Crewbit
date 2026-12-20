-- Migration 001: owner / settings / audit / events / idempotency (T02 foundation)
-- Additive SQLx migration; SQLite, WAL, foreign_keys=ON, UTC integer ms timestamps,
-- opaque TEXT IDs, SHA-256 digests, bool INTEGER CHECK 0/1, status CHECK enums.
-- No production data. Never hand-edit an applied migration; add forward migrations.

CREATE TABLE IF NOT EXISTS owner_auth (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    password_phc TEXT NOT NULL,
    initialized_at INTEGER NOT NULL,
    auth_epoch INTEGER NOT NULL DEFAULT 0,
    last_changed INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS sessions (
    token_hash TEXT PRIMARY KEY,
    owner_id INTEGER NOT NULL REFERENCES owner_auth(id) ON DELETE RESTRICT,
    auth_epoch INTEGER NOT NULL,
    csrf_hash TEXT NOT NULL,
    issued_at INTEGER NOT NULL,
    last_seen_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    revoked_at INTEGER,
    CHECK (revoked_at IS NULL OR revoked_at >= issued_at)
) WITHOUT ROWID;

CREATE INDEX IF NOT EXISTS idx_sessions_expires_at ON sessions(expires_at);
CREATE INDEX IF NOT EXISTS idx_sessions_owner ON sessions(owner_id, auth_epoch);

CREATE TABLE IF NOT EXISTS login_limits (
    bucket_hash TEXT PRIMARY KEY,
    failure_count INTEGER NOT NULL DEFAULT 0 CHECK (failure_count >= 0),
    reset_at INTEGER NOT NULL,
    blocked_until INTEGER
) WITHOUT ROWID;

CREATE INDEX IF NOT EXISTS idx_login_limits_reset_at ON login_limits(reset_at);

CREATE TABLE IF NOT EXISTS service_identities (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,
    capability_scope_json TEXT NOT NULL CHECK (
        json_valid(capability_scope_json) = 1
    ),
    expires_at INTEGER,
    revoked_at INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    row_version INTEGER NOT NULL DEFAULT 1,
    CHECK (revoked_at IS NULL OR expires_at IS NULL OR revoked_at <= expires_at)
);

CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    json_value TEXT NOT NULL CHECK (json_valid(json_value) = 1),
    revision INTEGER NOT NULL DEFAULT 1,
    updated_at INTEGER NOT NULL
) WITHOUT ROWID;

-- Key-encrypted secret storage rows; the key itself lives outside the database.
CREATE TABLE IF NOT EXISTS secret_refs (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    ciphertext BLOB NOT NULL,
    nonce BLOB NOT NULL,
    key_version TEXT NOT NULL,
    last_rotated_at INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    row_version INTEGER NOT NULL DEFAULT 1
);

-- Append-only access-restricted audit trail.
CREATE TABLE IF NOT EXISTS audit_events (
    id TEXT PRIMARY KEY,
    actor_type TEXT NOT NULL,
    actor_id TEXT NOT NULL,
    scope TEXT NOT NULL,
    action TEXT NOT NULL,
    target TEXT,
    result TEXT NOT NULL,
    safe_diff_json TEXT CHECK (json_valid(safe_diff_json) = 1),
    request_id TEXT NOT NULL,
    occurred_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_audit_events_scope_ts ON audit_events(scope, occurred_at);
CREATE INDEX IF NOT EXISTS idx_audit_events_actor_ts ON audit_events(actor_id, occurred_at);

-- Durable append-only event stream for SSE replay; sequence is monotonic.
CREATE TABLE IF NOT EXISTS events (
    sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    topic TEXT NOT NULL,
    project_id TEXT,
    entity_id TEXT NOT NULL,
    redacted_payload_json TEXT NOT NULL CHECK (json_valid(redacted_payload_json) = 1),
    occurred_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_events_topic_ts ON events(topic, occurred_at);

-- Idempotency ledger guarding external effects and retried operations.
CREATE TABLE IF NOT EXISTS idempotency_keys (
    actor_id TEXT NOT NULL,
    scope TEXT NOT NULL,
    key TEXT NOT NULL,
    request_digest TEXT NOT NULL,
    response_status INTEGER,
    response_ref TEXT,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    PRIMARY KEY (actor_id, scope, key)
) WITHOUT ROWID;

CREATE INDEX IF NOT EXISTS idx_idempotency_keys_expires_at ON idempotency_keys(expires_at);
