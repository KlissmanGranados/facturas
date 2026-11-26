-- Outcome of emailing an invoice to the client's billing address. Existing
-- rows stay untouched: never emailed.
ALTER TABLE invoices
    ADD COLUMN emailed_at TIMESTAMPTZ NULL,
    ADD COLUMN emailed_to TEXT NULL,
    ADD COLUMN email_mode TEXT NULL,
    ADD COLUMN email_error TEXT NULL,
    ADD CONSTRAINT invoices_email_mode_check CHECK (email_mode IS NULL OR email_mode IN ('manual', 'automatic'));
