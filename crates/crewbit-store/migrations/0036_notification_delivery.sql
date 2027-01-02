-- External alerts held back by the owner's notification preferences (T21): quiet hours or a digest. The in-app
-- notification stays the record; this table only holds what still has to leave, and its outcome. Bounded by the sender.
CREATE TABLE notification_outbox (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    channel_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (length(kind) <= 80),
    severity TEXT NOT NULL CHECK (severity IN ('info','warning','error')),
    subject TEXT NOT NULL CHECK (length(subject) <= 200),
    body TEXT NOT NULL CHECK (length(body) <= 2000),
    report_id TEXT,
    not_before INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    state TEXT NOT NULL DEFAULT 'pending' CHECK (state IN ('pending','sent','failed','skipped')),
    error_code TEXT CHECK (error_code IS NULL OR length(error_code) <= 60)
);
-- the same waiting message is queued once per channel
CREATE UNIQUE INDEX notification_outbox_pending ON notification_outbox(channel_id, kind, body) WHERE state = 'pending';
CREATE INDEX notification_outbox_due ON notification_outbox(state, not_before);
