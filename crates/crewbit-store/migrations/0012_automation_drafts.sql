-- Inert authoring records only. No dispatch, runtime or grant references.
CREATE TABLE automation_drafts (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK(kind IN ('agents','skills','workflows')),
    row_version INTEGER NOT NULL CHECK(row_version > 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE INDEX automation_recent ON automation_drafts(kind,updated_at DESC,id DESC);
CREATE TABLE automation_revisions (
    draft_id TEXT NOT NULL REFERENCES automation_drafts(id) ON DELETE RESTRICT,
    revision INTEGER NOT NULL CHECK(revision > 0),
    name TEXT NOT NULL,
    category TEXT NOT NULL,
    content TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY(draft_id,revision)
);
CREATE TRIGGER automation_revision_immutable BEFORE UPDATE ON automation_revisions
BEGIN SELECT RAISE(ABORT,'immutable revision'); END;
CREATE TRIGGER automation_revision_retain BEFORE DELETE ON automation_revisions
BEGIN SELECT RAISE(ABORT,'immutable revision'); END;
