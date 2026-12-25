-- Migration 017: integration instances. Several providers / MCP servers / webhooks of the same kind are
-- required (T20), so id and kind are no longer interchangeable. Existing rows keep their id (= kind) and data.
-- Probe tiers: 'detected' = local runtime found (CLI only); 'connected' = network connectivity verified.
CREATE TABLE integrations_v2 (
 id TEXT PRIMARY KEY CHECK(length(id) BETWEEN 1 AND 48),
 kind TEXT NOT NULL CHECK(length(kind) BETWEEN 1 AND 40),
 name TEXT NOT NULL DEFAULT '' CHECK(length(name) <= 80),
 config_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(config_json)=1 AND length(config_json) <= 8192),
 secret_ref TEXT REFERENCES secret_refs(id) ON DELETE SET NULL,
 enabled INTEGER NOT NULL DEFAULT 0 CHECK(enabled IN (0,1)),
 status TEXT NOT NULL DEFAULT 'disabled' CHECK(status IN ('disabled','unknown','detected','connected','unavailable')),
 config_revision INTEGER NOT NULL DEFAULT 1,
 observed_version TEXT,
 error_code TEXT,
 last_probe_at INTEGER,
 capabilities_json TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(capabilities_json)=1),
 details_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(details_json)=1 AND length(details_json) <= 16384),
 consecutive_failures INTEGER NOT NULL DEFAULT 0,
 next_retry_at INTEGER,
 created_at INTEGER NOT NULL,
 updated_at INTEGER NOT NULL,
 CHECK(enabled = 1 OR status = 'disabled')
);
INSERT INTO integrations_v2(id,kind,enabled,status,config_revision,observed_version,error_code,last_probe_at,capabilities_json,created_at,updated_at)
 SELECT id,kind,enabled,CASE WHEN status='connected' THEN 'detected' ELSE status END,config_revision,observed_version,error_code,last_probe_at,capabilities_json,created_at,updated_at FROM integrations;
DROP TABLE integrations;
ALTER TABLE integrations_v2 RENAME TO integrations;
CREATE INDEX integrations_kind ON integrations(kind);
