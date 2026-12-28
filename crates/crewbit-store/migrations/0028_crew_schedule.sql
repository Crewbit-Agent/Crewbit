-- Crew working schedule foundation (#207, Slice 1). Configuration only: nothing here starts an execution.
-- A Crew Member without a row is Manual with no schedule (the default for every existing and every newly created
-- member, including autonomously recruited ones). Rows are created only by an explicit owner action.
CREATE TABLE crew_schedules (
    crew_id TEXT PRIMARY KEY REFERENCES crew_members(id) ON DELETE CASCADE,
    mode TEXT NOT NULL DEFAULT 'manual' CHECK (mode IN ('manual','scheduled','autonomous')),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)),
    paused INTEGER NOT NULL DEFAULT 0 CHECK (paused IN (0,1)),
    paused_at INTEGER,
    time_zone TEXT NOT NULL DEFAULT 'UTC' CHECK (length(time_zone) BETWEEN 1 AND 64),
    all_day INTEGER NOT NULL DEFAULT 0 CHECK (all_day IN (0,1)),
    -- bit 0 = Monday .. bit 6 = Sunday
    days INTEGER NOT NULL DEFAULT 31 CHECK (days BETWEEN 0 AND 127),
    start_minute INTEGER NOT NULL DEFAULT 540 CHECK (start_minute BETWEEN 0 AND 1439),
    end_minute INTEGER NOT NULL DEFAULT 1020 CHECK (end_minute BETWEEN 0 AND 1439),
    -- the only supported behaviour: a running execution finishes inside its own budget and timeout
    outside_behavior TEXT NOT NULL DEFAULT 'finish_running' CHECK (outside_behavior IN ('finish_running')),
    heartbeat_enabled INTEGER NOT NULL DEFAULT 0 CHECK (heartbeat_enabled IN (0,1)),
    heartbeat_interval_s INTEGER NOT NULL DEFAULT 1800 CHECK (heartbeat_interval_s IN (300,900,1800,3600,7200,21600,43200,86400)),
    row_version INTEGER NOT NULL DEFAULT 1,
    updated_at INTEGER NOT NULL,
    -- an invalid schedule can never be stored as "unrestricted"
    CHECK (all_day = 1 OR days <> 0),
    CHECK (all_day = 1 OR start_minute <> end_minute),
    -- Heartbeat is meaningless for Manual members
    CHECK (mode <> 'manual' OR heartbeat_enabled = 0)
);
CREATE INDEX crew_schedules_by_mode ON crew_schedules(mode) WHERE mode <> 'manual';

-- Append-only owner decisions about a schedule (configured / paused / resumed). Bounded to the newest 200 per member.
CREATE TABLE crew_schedule_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    crew_id TEXT NOT NULL REFERENCES crew_members(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('configured','paused','resumed')),
    detail_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(detail_json) = 1),
    occurred_at INTEGER NOT NULL
);
CREATE INDEX crew_schedule_events_by_crew ON crew_schedule_events(crew_id, id DESC);
