-- Payment state of each invoice. Existing invoices start as pending.
ALTER TABLE invoices
    ADD COLUMN status TEXT NOT NULL DEFAULT 'PENDIENTE',
    ADD CONSTRAINT invoices_status_check CHECK (status IN ('PENDIENTE', 'PAGADA', 'ANULADA'));

COMMENT ON COLUMN invoices.status IS 'PENDIENTE (default), PAGADA or ANULADA.';
