-- Bank movements can no longer be ignored: they are either unreconciled or matched.
UPDATE bank_movements SET reconciliation_status = 'UNMATCHED' WHERE reconciliation_status = 'IGNORED';

ALTER TABLE bank_movements DROP CONSTRAINT bank_movements_status_check;
ALTER TABLE bank_movements
    ADD CONSTRAINT bank_movements_status_check CHECK (reconciliation_status IN ('UNMATCHED', 'MATCHED'));
