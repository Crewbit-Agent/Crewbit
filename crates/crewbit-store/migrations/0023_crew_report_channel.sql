-- Crew Member report delivery channel (#186). NULL means Notification In-app (always available). The reference is a
-- notification integration instance, never a manager relationship; deleting the integration falls back to In-app.
ALTER TABLE crew_members ADD COLUMN report_channel_integration_id TEXT REFERENCES integrations(id) ON DELETE SET NULL;
