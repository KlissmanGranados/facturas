-- Finished exports stay downloadable for 48 hours; then their files are
-- deleted and they remain listed as expired.
ALTER TABLE invoice_exports DROP CONSTRAINT invoice_exports_state_check;
ALTER TABLE invoice_exports ADD CONSTRAINT invoice_exports_state_check
    CHECK (state IN ('queued', 'running', 'finished', 'failed', 'expired'));

CREATE INDEX invoice_exports_finished_idx
    ON invoice_exports (finished_at)
    WHERE state = 'finished';
