-- Existing milestones remain editable; publication never replaces a baseline.
CREATE TABLE IF NOT EXISTS roadmap_details (
 milestone_id TEXT PRIMARY KEY REFERENCES roadmap_milestones(id) ON DELETE CASCADE,
 details TEXT NOT NULL CHECK(json_valid(details))
);
CREATE TABLE IF NOT EXISTS roadmap_publications (
 project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 version INTEGER NOT NULL CHECK(version>0),
 prd_id TEXT NOT NULL REFERENCES prd_versions(id),
 phases TEXT NOT NULL CHECK(json_valid(phases)),
 published_at INTEGER NOT NULL,
 PRIMARY KEY(project_id,version)
);
