-- Unified Skill Registry (#184). Built-in, Imported and Custom skills share these tables.
-- Content is the open Agent Skills package (SKILL.md + supporting files); revisions are immutable so a
-- future execution can record the exact (skill_id, revision, digest) it used. Skills carry no permissions.
CREATE TABLE skills (
    id TEXT PRIMARY KEY,
    slug TEXT NOT NULL UNIQUE,
    origin TEXT NOT NULL CHECK(origin IN ('builtin','imported','custom')),
    category TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK(enabled IN (0,1)),
    current_revision INTEGER NOT NULL CHECK(current_revision > 0),
    builtin_version INTEGER,
    source_kind TEXT,
    source_ref TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE INDEX skills_origin ON skills(origin);
CREATE INDEX skills_category ON skills(category);
CREATE TABLE skill_revisions (
    skill_id TEXT NOT NULL REFERENCES skills(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK(revision > 0),
    title TEXT NOT NULL,
    description TEXT NOT NULL,
    skill_md TEXT NOT NULL,
    digest TEXT NOT NULL,
    has_scripts INTEGER NOT NULL CHECK(has_scripts IN (0,1)),
    file_count INTEGER NOT NULL,
    total_bytes INTEGER NOT NULL,
    source_revision TEXT,
    created_at INTEGER NOT NULL,
    PRIMARY KEY(skill_id, revision)
);
CREATE TABLE skill_files (
    skill_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    path TEXT NOT NULL,
    size INTEGER NOT NULL,
    sha256 TEXT NOT NULL,
    is_script INTEGER NOT NULL CHECK(is_script IN (0,1)),
    content BLOB NOT NULL,
    PRIMARY KEY(skill_id, revision, path),
    FOREIGN KEY(skill_id, revision) REFERENCES skill_revisions(skill_id, revision) ON DELETE CASCADE
);
CREATE TRIGGER skill_revision_immutable BEFORE UPDATE ON skill_revisions
BEGIN SELECT RAISE(ABORT,'immutable skill revision'); END;
CREATE TRIGGER skill_file_immutable BEFORE UPDATE ON skill_files
BEGIN SELECT RAISE(ABORT,'immutable skill file'); END;
-- Old inert skill drafts (0012) are carried over once as Custom skills; the draft tables stay untouched.
CREATE TABLE skill_legacy_migrations (
    draft_id TEXT PRIMARY KEY,
    skill_id TEXT NOT NULL
);
