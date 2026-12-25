-- Migration 016: optional integration registry (T20). One row per integration kind.
-- No credential material is stored here; protected secrets need an approved AEAD dependency (separate CR).
CREATE TABLE integrations (
 id TEXT PRIMARY KEY CHECK(length(id) BETWEEN 1 AND 40),
 kind TEXT NOT NULL UNIQUE CHECK(kind = id),
 enabled INTEGER NOT NULL DEFAULT 0 CHECK(enabled IN (0,1)),
 status TEXT NOT NULL DEFAULT 'disabled' CHECK(status IN ('disabled','unknown','connected','unavailable')),
 config_revision INTEGER NOT NULL DEFAULT 1,
 observed_version TEXT,
 error_code TEXT,
 last_probe_at INTEGER,
 capabilities_json TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(capabilities_json)=1),
 created_at INTEGER NOT NULL,
 updated_at INTEGER NOT NULL,
 CHECK(enabled = 1 OR status = 'disabled')
);
