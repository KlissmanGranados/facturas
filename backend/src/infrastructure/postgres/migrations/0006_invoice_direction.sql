-- Direction of each invoice: 'issued' (receivable, Cobrar) or 'received'
-- (payable, Pagar). Existing invoices and exports stay 'issued'. Issued
-- numbers keep their per-account uniqueness; received numbers are the
-- supplier's own, so they are unique per account and supplier instead.
ALTER TABLE invoices
    ADD COLUMN direction TEXT NOT NULL DEFAULT 'issued',
    ADD CONSTRAINT invoices_direction_check CHECK (direction IN ('issued', 'received'));

ALTER TABLE invoices DROP CONSTRAINT invoices_number_key;

CREATE UNIQUE INDEX invoices_number_key
    ON invoices (owner_id, invoice_number)
    WHERE direction = 'issued';

CREATE UNIQUE INDEX invoices_received_number_key
    ON invoices (owner_id, client_id, invoice_number)
    WHERE direction = 'received';

CREATE INDEX invoices_owner_direction_date_idx
    ON invoices (owner_id, direction, date DESC, id DESC);

ALTER TABLE invoice_exports
    ADD COLUMN direction TEXT NOT NULL DEFAULT 'issued',
    ADD CONSTRAINT invoice_exports_direction_check CHECK (direction IN ('issued', 'received'));

COMMENT ON COLUMN invoices.direction IS 'issued (default, Cobrar) or received (Pagar).';
COMMENT ON COLUMN invoice_exports.direction IS 'Direction of every invoice in the export.';
