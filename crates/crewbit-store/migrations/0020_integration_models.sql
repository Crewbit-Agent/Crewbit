-- Discovered model identifiers per Brain instance (#22). `integrations.details_json` is capped at 16 KiB, which a
-- router with a large catalogue exceeds, so identifiers live in their own bounded table (<= 5000 rows per instance,
-- written by the server) instead of being truncated. Replaced as a whole by every successful discovery.
CREATE TABLE integration_models (
    integration_id TEXT NOT NULL REFERENCES integrations(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    model_id TEXT NOT NULL CHECK(length(model_id) BETWEEN 1 AND 200),
    PRIMARY KEY (integration_id, position)
) WITHOUT ROWID;
