-- Functional Crew Management, slice 1 (#186): persistent Crew Members, organisation and Skill assignments.
-- A Crew Member references existing Engine / Brain integration instances (never credentials) and Skills (never copies of
-- SKILL.md). Skill assignments pin (revision, digest) and use ON DELETE RESTRICT so a referenced Skill cannot be deleted.
-- Activity is written to the existing append-only `audit_events` (scope 'crew'); no parallel history table.
CREATE TABLE crew_members (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 80),
    role TEXT NOT NULL CHECK(length(role) BETWEEN 1 AND 80),
    avatar TEXT NOT NULL DEFAULT '' CHECK(length(avatar) <= 32),
    description TEXT NOT NULL DEFAULT '' CHECK(length(description) <= 600),
    responsibilities TEXT NOT NULL DEFAULT '' CHECK(length(responsibilities) <= 4000),
    objectives TEXT NOT NULL DEFAULT '' CHECK(length(objectives) <= 4000),
    instructions TEXT NOT NULL DEFAULT '' CHECK(length(instructions) <= 16000),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK(enabled IN (0,1)),
    engine_integration_id TEXT REFERENCES integrations(id) ON DELETE SET NULL,
    brain_mode TEXT NOT NULL DEFAULT 'none' CHECK(brain_mode IN ('none','integration','engine_managed')),
    brain_integration_id TEXT REFERENCES integrations(id) ON DELETE SET NULL,
    brain_model TEXT CHECK(brain_model IS NULL OR length(brain_model) BETWEEN 1 AND 200),
    manager_id TEXT REFERENCES crew_members(id) ON DELETE RESTRICT,
    recruited_by TEXT REFERENCES crew_members(id) ON DELETE RESTRICT,
    duplicated_from TEXT REFERENCES crew_members(id) ON DELETE SET NULL,
    creation_source TEXT NOT NULL CHECK(creation_source IN ('human','crew_recruited','duplicated')),
    created_by_kind TEXT NOT NULL CHECK(created_by_kind IN ('owner','crew')),
    created_by_id TEXT NOT NULL,
    archived_at INTEGER,
    row_version INTEGER NOT NULL DEFAULT 1 CHECK(row_version > 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    CHECK(manager_id IS NULL OR manager_id <> id),
    CHECK(brain_mode = 'integration' OR (brain_integration_id IS NULL AND brain_model IS NULL)),
    CHECK(creation_source <> 'crew_recruited' OR recruited_by IS NOT NULL)
);
CREATE INDEX crew_manager ON crew_members(manager_id);
CREATE INDEX crew_recent ON crew_members(archived_at, updated_at DESC, id);
-- Defence in depth: the repository rejects reporting cycles, and the database refuses them even for a direct write.
CREATE TRIGGER crew_manager_acyclic BEFORE UPDATE OF manager_id ON crew_members
WHEN NEW.manager_id IS NOT NULL
BEGIN
    SELECT RAISE(ABORT, 'crew reporting cycle') WHERE EXISTS (
        WITH RECURSIVE up(id) AS (
            SELECT NEW.manager_id
            UNION
            SELECT m.manager_id FROM crew_members m JOIN up ON m.id = up.id WHERE m.manager_id IS NOT NULL
        ) SELECT 1 FROM up WHERE id = NEW.id
    );
END;
CREATE TABLE crew_member_skills (
    crew_id TEXT NOT NULL REFERENCES crew_members(id) ON DELETE CASCADE,
    skill_id TEXT NOT NULL REFERENCES skills(id) ON DELETE RESTRICT,
    pinned_revision INTEGER NOT NULL CHECK(pinned_revision > 0),
    pinned_digest TEXT NOT NULL,
    assigned_by_kind TEXT NOT NULL CHECK(assigned_by_kind IN ('owner','crew')),
    assigned_by_id TEXT NOT NULL,
    assigned_at INTEGER NOT NULL,
    PRIMARY KEY (crew_id, skill_id)
) WITHOUT ROWID;
CREATE INDEX crew_skill_by_skill ON crew_member_skills(skill_id);
