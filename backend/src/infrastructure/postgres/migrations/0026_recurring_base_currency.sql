-- A recurring template can write its item prices in the base (reference)
-- currency and have them converted to the invoice currency at generation.
-- Existing templates keep their prices in the invoice currency.
ALTER TABLE recurring_invoices
    ADD COLUMN amounts_in TEXT NOT NULL DEFAULT 'invoice',
    ADD CONSTRAINT recurring_invoices_amounts_in_check CHECK (amounts_in IN ('invoice', 'base'));

-- The exchange rate a run generated its invoice with (same type as
-- invoices.exchange_rate); NULL when none was needed or the run failed.
ALTER TABLE recurring_invoice_runs
    ADD COLUMN rate DOUBLE PRECISION;
