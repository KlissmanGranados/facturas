-- Collection notes (issued invoices) are numbered by the server, in a fiscal
-- and a non-fiscal sequence per account. Non-fiscal numbers carry the `NF-`
-- prefix, so the unique index on (owner_id, invoice_number) for issued
-- invoices already keeps both sequences apart.
ALTER TABLE invoices
    ADD COLUMN fiscal BOOLEAN NOT NULL DEFAULT true,
    ADD CONSTRAINT invoices_received_fiscal_check CHECK (direction = 'issued' OR fiscal);

-- One row per account and sequence, created on first use (seeded from the
-- highest number already stored) and advanced in the invoice's transaction.
CREATE TABLE invoice_number_sequences (
    owner_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    fiscal BOOLEAN NOT NULL,
    last_value BIGINT NOT NULL,
    PRIMARY KEY (owner_id, fiscal)
);
