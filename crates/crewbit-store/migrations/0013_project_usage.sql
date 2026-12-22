-- Old checkpoints reported arbitrary work units, not currency.
ALTER TABLE execution_jobs RENAME COLUMN consumed_units TO checkpoint_units;
ALTER TABLE execution_jobs ADD COLUMN consumed_units INTEGER
    CHECK (consumed_units IS NULL OR (typeof(consumed_units)='integer' AND consumed_units>=0));
ALTER TABLE execution_jobs ADD COLUMN cost_currency TEXT;
ALTER TABLE execution_jobs ADD COLUMN project_id TEXT REFERENCES projects(id) ON DELETE RESTRICT;
CREATE UNIQUE INDEX execution_job_scope ON execution_jobs(id,project_id);

CREATE TABLE usage_events (
    provider TEXT NOT NULL,
    request_id TEXT NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE RESTRICT,
    job_id TEXT,
    model TEXT NOT NULL,
    input_tokens INTEGER NOT NULL CHECK(input_tokens>=0),
    output_tokens INTEGER NOT NULL CHECK(output_tokens>=0),
    cost_micros INTEGER CHECK(cost_micros IS NULL OR (typeof(cost_micros)='integer' AND cost_micros>=0)),
    currency TEXT CHECK(currency GLOB '[A-Z][A-Z][A-Z]'),
    pricing_source TEXT NOT NULL CHECK(pricing_source IN ('owner_import','provider')),
    occurred_at INTEGER NOT NULL,
    PRIMARY KEY(provider,request_id),
    CHECK((cost_micros IS NULL) = (currency IS NULL)),
    FOREIGN KEY(job_id,project_id) REFERENCES execution_jobs(id,project_id) ON DELETE RESTRICT
);
CREATE INDEX usage_project_time ON usage_events(project_id,occurred_at);
CREATE INDEX usage_job ON usage_events(job_id);
CREATE TRIGGER usage_immutable BEFORE UPDATE ON usage_events BEGIN
    SELECT RAISE(ABORT,'immutable charge');
END;
CREATE TRIGGER usage_retain BEFORE DELETE ON usage_events BEGIN
    SELECT RAISE(ABORT,'immutable charge');
END;

-- Receipts may arrive after completion. Never change lease, state or checkpoint.
-- An incomplete or mixed-currency job has no single monetary total.
CREATE TRIGGER usage_job_total AFTER INSERT ON usage_events WHEN NEW.job_id IS NOT NULL BEGIN
    -- A NULL total after the first receipt stays unknown. Indexed existence
    -- check avoids re-summing the full job on each new request.
    UPDATE execution_jobs
    SET consumed_units = CASE
          WHEN cost_currency=NEW.currency THEN consumed_units+NEW.cost_micros
          WHEN NOT EXISTS(SELECT 1 FROM usage_events WHERE job_id=NEW.job_id AND rowid<>NEW.rowid)
            THEN NEW.cost_micros END,
        cost_currency = CASE
          WHEN cost_currency=NEW.currency THEN cost_currency
          WHEN NOT EXISTS(SELECT 1 FROM usage_events WHERE job_id=NEW.job_id AND rowid<>NEW.rowid)
            THEN NEW.currency END
    WHERE id=NEW.job_id AND project_id=NEW.project_id;
END;
