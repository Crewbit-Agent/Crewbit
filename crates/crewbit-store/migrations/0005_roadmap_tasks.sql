-- Migration 005: project roadmap, milestones, Kanban tasks and dependency edges.
CREATE TABLE IF NOT EXISTS roadmap_milestones (
 id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 title TEXT NOT NULL, description TEXT, position INTEGER NOT NULL DEFAULT 0,
 status TEXT NOT NULL CHECK(status IN ('planned','active','completed','blocked')),
 created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, row_version INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX IF NOT EXISTS idx_roadmap_milestones_project ON roadmap_milestones(project_id, position);
CREATE TABLE IF NOT EXISTS roadmap_tasks (
 id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 milestone_id TEXT REFERENCES roadmap_milestones(id) ON DELETE SET NULL,
 title TEXT NOT NULL, description TEXT, lane TEXT NOT NULL CHECK(lane IN ('backlog','planned','in_progress','review','done','blocked')),
 priority TEXT NOT NULL CHECK(priority IN ('low','medium','high','critical')),
 acceptance_json TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(acceptance_json)=1),
 status TEXT NOT NULL CHECK(status IN ('draft','ready','running','paused','failed','completed')),
 external_issue_key TEXT, external_branch_key TEXT, retry_count INTEGER NOT NULL DEFAULT 0,
 created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, row_version INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX IF NOT EXISTS idx_roadmap_tasks_project_lane ON roadmap_tasks(project_id,lane,updated_at DESC);
CREATE TABLE IF NOT EXISTS task_dependencies (
 task_id TEXT NOT NULL REFERENCES roadmap_tasks(id) ON DELETE CASCADE,
 depends_on_id TEXT NOT NULL REFERENCES roadmap_tasks(id) ON DELETE CASCADE,
 PRIMARY KEY(task_id,depends_on_id), CHECK(task_id <> depends_on_id)
);
CREATE TABLE IF NOT EXISTS task_revisions (
 id TEXT PRIMARY KEY, task_id TEXT NOT NULL REFERENCES roadmap_tasks(id) ON DELETE CASCADE,
 reason TEXT NOT NULL, base_row_version INTEGER NOT NULL, state TEXT NOT NULL CHECK(state IN ('requested','applied','rejected')),
 created_at INTEGER NOT NULL
);
