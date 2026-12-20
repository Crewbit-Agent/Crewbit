-- Migration 002: local project storage state, repositories (metadata only),
-- provision_steps, transaction outbox, native knowledge foundation.
-- Additive; covers T02 scope: projects.local_storage_state + manifest, outbox,
-- idempotent provision_operations, knowledge_notes/versions, history_entries.
-- Project-scoped references validate project ownership via composite keys.

CREATE TABLE IF NOT EXISTS projects (
    id TEXT PRIMARY KEY,
    slug TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    description TEXT,
    status TEXT NOT NULL,
    output_locale TEXT,
    template_origin TEXT,
    archived_at INTEGER,
    local_storage_state TEXT NOT NULL CHECK (local_storage_state IN ('preparing','ready','blocked')),
    storage_relpath TEXT NOT NULL UNIQUE,
    storage_manifest_digest TEXT,
    scm_state TEXT NOT NULL CHECK (scm_state IN ('not_configured','pending','connected','degraded','blocked')),
    scm_last_verified_at INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    row_version INTEGER NOT NULL DEFAULT 1
);

CREATE INDEX IF NOT EXISTS idx_projects_updated_at ON projects(updated_at DESC);

-- Metadata-only repository rows; actual GitHub effects are external and later tasks.
CREATE TABLE IF NOT EXISTS repositories (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL UNIQUE REFERENCES projects(id) ON DELETE RESTRICT,
    integration_id TEXT,
    github_repo_id INTEGER UNIQUE,
    owner TEXT,
    name TEXT,
    visibility TEXT,
    release_branch TEXT,
    integration_branch TEXT NOT NULL DEFAULT 'development' CHECK (integration_branch = 'development'),
    confirmed_base_sha TEXT,
    protection_state TEXT,
    last_sync INTEGER,
    github_connection_id TEXT,
    observed_default_branch TEXT,
    policy_revision TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    row_version INTEGER NOT NULL DEFAULT 1
);

CREATE INDEX IF NOT EXISTS idx_repositories_project_id ON repositories(project_id);

-- Durable unique operation ledger for idempotent provisioning
-- (directory/repo/branch/issue creation) with safe retry reconciliation.
CREATE TABLE IF NOT EXISTS provision_operations (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('local_storage','repo','branch','issue')),
    operation_key TEXT NOT NULL UNIQUE,
    state TEXT NOT NULL,
    external_id TEXT,
    attempt_count INTEGER NOT NULL DEFAULT 0 CHECK (attempt_count >= 0),
    next_attempt_at INTEGER,
    last_error TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    row_version INTEGER NOT NULL DEFAULT 1
);

CREATE INDEX IF NOT EXISTS idx_provision_operations_project_id ON provision_operations(project_id, kind);
CREATE INDEX IF NOT EXISTS idx_provision_operations_next_attempt ON provision_operations(next_attempt_at);

-- Transactional outbox for durable external effects; never holds raw secrets.
CREATE TABLE IF NOT EXISTS outbox (
    id TEXT PRIMARY KEY,
    operation_key TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL,
    payload_json TEXT NOT NULL CHECK (json_valid(payload_json) = 1),
    state TEXT NOT NULL CHECK (state IN ('pending','claimed','done','failed','cancelled')),
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    next_attempt_at INTEGER,
    lease_owner TEXT,
    fence INTEGER NOT NULL DEFAULT 0,
    external_id TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    row_version INTEGER NOT NULL DEFAULT 1
);

CREATE INDEX IF NOT EXISTS idx_outbox_state_next_attempt ON outbox(state, next_attempt_at);
CREATE INDEX IF NOT EXISTS idx_outbox_lease_owner ON outbox(lease_owner, fence);

-- Native knowledge foundation: versioned Markdown note content with immutable versions.
CREATE TABLE IF NOT EXISTS knowledge_notes (
    id TEXT PRIMARY KEY,
    project_id TEXT REFERENCES projects(id) ON DELETE CASCADE,
    scope TEXT NOT NULL,
    source_kind TEXT NOT NULL CHECK (source_kind IN ('native','imported','obsidian')),
    relative_path TEXT,
    title TEXT NOT NULL,
    status TEXT NOT NULL,
    current_version_id TEXT,
    last_synced_hash TEXT,
    conflict_state TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    row_version INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS knowledge_versions (
    id TEXT PRIMARY KEY,
    note_id TEXT NOT NULL REFERENCES knowledge_notes(id) ON DELETE CASCADE,
    version_no INTEGER NOT NULL,
    markdown TEXT NOT NULL,
    digest TEXT NOT NULL,
    provenance_json TEXT,
    created_at INTEGER NOT NULL,
    validated_at INTEGER NOT NULL,
    UNIQUE (note_id, version_no)
);

CREATE INDEX IF NOT EXISTS idx_knowledge_versions_note ON knowledge_versions(note_id, version_no DESC);

-- Scoped history snapshots before archive/hard-delete of referenced records.
CREATE TABLE IF NOT EXISTS history_entries (
    id TEXT PRIMARY KEY,
    project_id TEXT REFERENCES projects(id) ON DELETE RESTRICT,
    kind TEXT NOT NULL,
    ref_type TEXT NOT NULL,
    ref_id TEXT NOT NULL,
    source_sha TEXT,
    snapshot_digest TEXT,
    summary TEXT,
    occurred_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_history_entries_project_ts ON history_entries(project_id, occurred_at);

-- FTS5 over validated native note titles and body (synchronous, durable).
-- Standalone index maintained by triggers over immutable knowledge_versions;
-- title is captured from the note at version-insert time.
CREATE VIRTUAL TABLE IF NOT EXISTS knowledge_fts USING fts5(
    title,
    body,
    note_id UNINDEXED,
    version_no UNINDEXED
);

CREATE TRIGGER IF NOT EXISTS knowledge_fts_ai AFTER INSERT ON knowledge_versions BEGIN
    INSERT INTO knowledge_fts(rowid, title, body, note_id, version_no)
    VALUES (
        new.rowid,
        (SELECT title FROM knowledge_notes WHERE id = new.note_id),
        new.markdown,
        new.note_id,
        new.version_no
    );
END;

CREATE TRIGGER IF NOT EXISTS knowledge_fts_ad AFTER DELETE ON knowledge_versions BEGIN
    DELETE FROM knowledge_fts
    WHERE note_id = old.note_id AND version_no = old.version_no;
END;
