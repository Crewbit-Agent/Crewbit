-- Migration 007: visual prototype pages, drafts and immutable versions.
CREATE TABLE IF NOT EXISTS prototype_pages (
 id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 title TEXT NOT NULL, slug TEXT NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
 row_version INTEGER NOT NULL DEFAULT 1, UNIQUE(project_id, slug)
);
CREATE TABLE IF NOT EXISTS prototype_drafts (
 page_id TEXT PRIMARY KEY REFERENCES prototype_pages(id) ON DELETE CASCADE,
 tree_json TEXT NOT NULL CHECK(json_valid(tree_json)=1), revision INTEGER NOT NULL DEFAULT 1,
 updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS prototype_versions (
 id TEXT PRIMARY KEY, page_id TEXT NOT NULL REFERENCES prototype_pages(id) ON DELETE CASCADE,
 revision INTEGER NOT NULL, tree_json TEXT NOT NULL CHECK(json_valid(tree_json)=1), digest TEXT NOT NULL,
 created_at INTEGER NOT NULL, UNIQUE(page_id, revision)
);
CREATE INDEX IF NOT EXISTS idx_prototype_pages_project ON prototype_pages(project_id, updated_at DESC);
