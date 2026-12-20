-- Migration 004: project-scoped PRD documents and immutable versions.
CREATE TABLE IF NOT EXISTS prd_documents (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('draft','approved')),
    current_version_id TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    row_version INTEGER NOT NULL DEFAULT 1,
    UNIQUE(project_id)
);

CREATE TABLE IF NOT EXISTS prd_versions (
    id TEXT PRIMARY KEY,
    document_id TEXT NOT NULL REFERENCES prd_documents(id) ON DELETE CASCADE,
    version_no INTEGER NOT NULL,
    sections_json TEXT NOT NULL CHECK (json_valid(sections_json) = 1),
    digest TEXT NOT NULL,
    source TEXT NOT NULL CHECK (source IN ('manual','generated','revision')),
    approved_at INTEGER,
    created_at INTEGER NOT NULL,
    UNIQUE(document_id, version_no)
);
CREATE INDEX IF NOT EXISTS idx_prd_versions_document ON prd_versions(document_id, version_no DESC);
