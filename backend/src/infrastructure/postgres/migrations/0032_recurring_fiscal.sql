-- A recurring template picks the number sequence of the collection notes it
-- generates: fiscal (default, also every existing template) or non-fiscal.
ALTER TABLE recurring_invoices
    ADD COLUMN fiscal BOOLEAN NOT NULL DEFAULT true;
