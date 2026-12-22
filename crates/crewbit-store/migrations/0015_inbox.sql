-- One durable state per job transition, independent of notification delivery.
CREATE TABLE inbox_state (
    sequence INTEGER PRIMARY KEY REFERENCES execution_logs(sequence) ON DELETE CASCADE,
    is_read INTEGER NOT NULL DEFAULT 0 CHECK(is_read IN (0,1)),
    archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1))
);
CREATE INDEX inbox_recent ON execution_logs(sequence DESC) WHERE status IN ('paused','failed');
