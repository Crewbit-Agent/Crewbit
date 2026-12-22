-- Only observe scoped jobs from this migration onward. Never copy free text.
CREATE TABLE execution_logs (
    sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id TEXT NOT NULL,
    job_id TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('queued','running','paused','failed','succeeded')),
    attempts INTEGER NOT NULL,
    occurred_at INTEGER NOT NULL
);
CREATE INDEX logs_scope ON execution_logs(project_id,sequence);
CREATE TRIGGER log_scoped_insert AFTER INSERT ON execution_jobs
WHEN NEW.project_id IS NOT NULL BEGIN
    INSERT INTO execution_logs(project_id,job_id,status,attempts,occurred_at)
    VALUES(NEW.project_id,NEW.id,NEW.status,NEW.attempts,NEW.updated_at);
END;
CREATE TRIGGER log_scoped_change AFTER UPDATE OF project_id,status,attempts ON execution_jobs
WHEN NEW.project_id IS NOT NULL AND
    (OLD.project_id IS NOT NEW.project_id OR OLD.status<>NEW.status OR OLD.attempts<>NEW.attempts)
BEGIN
    INSERT INTO execution_logs(project_id,job_id,status,attempts,occurred_at)
    VALUES(NEW.project_id,NEW.id,NEW.status,NEW.attempts,NEW.updated_at);
END;
CREATE TRIGGER log_immutable BEFORE UPDATE ON execution_logs BEGIN
    SELECT RAISE(ABORT,'immutable log');
END;
