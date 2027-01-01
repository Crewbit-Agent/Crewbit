-- Crew-assisted Project creation (#226 Slice C). One row links one discovery draft to the one Project created from it:
-- the primary key makes creation idempotent, and the row is the durable state of the optional repository step.
-- Discovery content, turns and usage stay where they are; nothing is copied or re-attributed.
CREATE TABLE project_provisionings (
    session_id TEXT PRIMARY KEY REFERENCES discovery_sessions(id) ON DELETE RESTRICT,
    project_id TEXT NOT NULL UNIQUE REFERENCES projects(id) ON DELETE RESTRICT,
    owner_id TEXT NOT NULL,
    brief_revision INTEGER NOT NULL,
    plan_digest TEXT NOT NULL,
    crew_id TEXT NOT NULL,
    crew_name TEXT NOT NULL,
    skills_json TEXT NOT NULL CHECK (json_valid(skills_json) = 1),
    starting_point_json TEXT NOT NULL CHECK (json_valid(starting_point_json) = 1),
    provenance_json TEXT NOT NULL CHECK (json_valid(provenance_json) = 1),
    repo_action TEXT NOT NULL CHECK (repo_action IN ('none','existing','new')),
    repo_integration_id TEXT,
    repo_full_name TEXT,
    repo_private INTEGER NOT NULL DEFAULT 1 CHECK (repo_private IN (0,1)),
    repo_state TEXT NOT NULL CHECK (repo_state IN ('none','pending','running','linked','failed','unknown','review','skipped')),
    repo_error TEXT,
    repo_facts_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(repo_facts_json) = 1),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    CHECK ((repo_action = 'none') = (repo_state = 'none'))
);
