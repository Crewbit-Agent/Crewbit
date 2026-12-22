-- Provider observations are read-only to browser clients. Reconnection fences old rows.
CREATE TABLE scm_delivery_observations (
 connection_id TEXT NOT NULL REFERENCES scm_connections(id) ON DELETE CASCADE,
 connection_revision INTEGER NOT NULL,
 repository_id INTEGER NOT NULL CHECK(repository_id > 0),
 kind TEXT NOT NULL CHECK(kind IN ('ci','release')),
 external_id TEXT NOT NULL CHECK(length(external_id) BETWEEN 1 AND 64),
 title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 256),
 branch TEXT NOT NULL CHECK(length(branch) BETWEEN 1 AND 255),
 head_sha TEXT NOT NULL CHECK(length(head_sha)=40 AND head_sha NOT GLOB '*[^0-9a-f]*'),
 state TEXT NOT NULL,
 observed_at INTEGER NOT NULL,
 CHECK((kind='ci' AND state IN ('queued','running','passed','failed','canceled'))
    OR (kind='release' AND state IN ('draft','review','published'))),
 PRIMARY KEY(connection_id,connection_revision,repository_id,kind,external_id)
);
CREATE INDEX delivery_recent ON scm_delivery_observations
 (connection_id,connection_revision,repository_id,kind,observed_at DESC,external_id DESC);
