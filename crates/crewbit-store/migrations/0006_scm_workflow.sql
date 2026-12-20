-- Migration 006: verified SCM read model and attribution preferences.
CREATE TABLE IF NOT EXISTS scm_connections (
 id TEXT PRIMARY KEY,
 project_id TEXT NOT NULL UNIQUE REFERENCES projects(id) ON DELETE CASCADE,
 repository_id INTEGER,
 repository_owner TEXT NOT NULL,
 repository_name TEXT NOT NULL,
 actor_login TEXT NOT NULL,
 actor_id INTEGER,
 default_branch TEXT NOT NULL,
 integration_branch TEXT NOT NULL CHECK(integration_branch = 'development'),
 policy_verified INTEGER NOT NULL DEFAULT 0 CHECK(policy_verified IN (0,1)),
 capabilities_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(capabilities_json)=1),
 observed_head_sha TEXT,
 verified_at INTEGER,
 created_at INTEGER NOT NULL,
 updated_at INTEGER NOT NULL,
 row_version INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE IF NOT EXISTS attribution_preferences (
 project_id TEXT PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
 enabled INTEGER NOT NULL DEFAULT 0 CHECK(enabled IN (0,1)),
 consent_revision TEXT NOT NULL DEFAULT '0',
 identity_state TEXT NOT NULL DEFAULT 'pending' CHECK(identity_state IN ('pending','verified','mismatch')),
 identity_name TEXT,
 identity_email TEXT,
 identity_login TEXT,
 updated_at INTEGER NOT NULL,
 row_version INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE IF NOT EXISTS scm_pull_requests (
 id TEXT PRIMARY KEY,
 project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 task_id TEXT REFERENCES roadmap_tasks(id) ON DELETE SET NULL,
 issue_key TEXT NOT NULL,
 branch_name TEXT NOT NULL,
 base_branch TEXT NOT NULL CHECK(base_branch = 'development'),
 head_sha TEXT NOT NULL,
 state TEXT NOT NULL CHECK(state IN ('requested','open','merged','closed','stale')),
 external_number INTEGER,
 created_at INTEGER NOT NULL,
 updated_at INTEGER NOT NULL,
 UNIQUE(project_id, issue_key, head_sha)
);
CREATE INDEX IF NOT EXISTS idx_scm_pull_requests_project ON scm_pull_requests(project_id, updated_at DESC);
