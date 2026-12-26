-- UAT-03 (#168): repeated alerts for the same integration and error are folded into one row with an occurrence
-- count and last occurrence time; recovery resolves the open alert. Additive only; 0018 is unchanged.
ALTER TABLE notifications ADD COLUMN occurrences INTEGER NOT NULL DEFAULT 1;
ALTER TABLE notifications ADD COLUMN last_at INTEGER;
ALTER TABLE notifications ADD COLUMN resolved_at INTEGER;
CREATE INDEX notifications_open ON notifications(kind, entity_id) WHERE resolved_at IS NULL;
